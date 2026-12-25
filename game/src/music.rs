//! Background music: the pieces in assets/music/tracks.txt (musicdata.rs),
//! streamed from the disc as XA-ADPCM. The drive decodes them in hardware and
//! feeds the SPU's CD input, so the CPU does no audio work; what costs anything
//! is the handful of drive commands that start a piece, stop it and ask where
//! its head is.
//!
//! When a piece plays follows Java Edition (music_plan.rs, AUDIT.md): music is
//! not looped, a random delay separates the pieces, the title screen starts
//! immediately, the menu music stops when a world loads, and the pause menu
//! does not stop it. The MUSIC slider is Java's: at 0 nothing plays and the
//! delay runs on, and it is saved only by SAVE SETTINGS.
//!
//! The drive cannot read data while a piece streams, so every disc read the
//! game makes (the sound bank, the song files' directory entries) happens in
//! `init`, before the first piece can start. Nothing reads the disc afterwards.
//! Anything that ever does must `stop` first and let the scheduler start the
//! next piece at its own delay.

use crate::music_plan as plan;
use crate::musicdata::{FILES, SONG_NAMES, TRACKS};
use psx_font::FontAtlas;
use psx_fx::rng::LcgRng;
use psx_hw::cd::{MODE_CDDA, STAT_PLAYING};
use psx_io::cd::xa::{DriveSpeed, Event, File, Player};
use psx_io::cd::bcd_to_bin;
use psx_io::iso;
use psx_io::periph::Cd;
use psx_pack::cd::{SectorReader, SECTOR_WORDS};
use psx_rt::{interrupts, tty};
use psx_spu::CdVolume;

/// The song files are `MUSIC1.XA`, `MUSIC2.XA` and so on in the disc's root
/// directory, encoded for single speed with file number n in `MUSIC<n>.XA`
/// (assets/music/MUSIC<n>.json), one channel per song.

/// Vblanks between asking the drive where its head is: once a second while a
/// song plays, ten times a second for the last ten seconds so the song ends
/// near its own length.
const POLL_VBLANKS: u32 = 60;
const POLL_END_VBLANKS: u32 = 6;
const END_WINDOW_MS: u32 = 10_000;
/// The receipt is rewritten at least this often.
psx_telemetry::receipts! {
    const RECEIPT_VBLANKS: u32 = 30;
}
/// Wait before asking the drive again after it refused to start a song.
const RETRY_VBLANKS: u32 = 600;

/// Headless scheduling checks only (the `music-lab` feature): the 10 to 20
/// minute delay is 5 to 10 seconds and every song is cut at 12 seconds, so a
/// journey can walk several songs. Never ship.
const LAB: bool = cfg!(feature = "music-lab");
const LAB_LENGTH_MS: u32 = 12_000;

#[derive(Copy, Clone, PartialEq, Eq)]
enum Phase {
    /// No song file on the disc.
    Off,
    /// Ready, but no screen has said when the first song is due.
    Idle,
    /// Counting down to the next song.
    Waiting,
    /// A song is streaming.
    Playing,
}

/// Jukebox sources and play modes, also used by `jukebox.rs`.
pub const SRC_GAME: u8 = 0;
pub const SRC_CD: u8 = 1;
pub const MODE_ONCE: u8 = 0;
pub const MODE_LOOP: u8 = 1;
pub const MODE_ALL: u8 = 2;

const CD_IDLE: u8 = 0;
const CD_WAIT_STOP: u8 = 1;
const CD_STARTING: u8 = 2;
const CD_PLAYING: u8 = 3;
const CD_SPINS: u32 = 131_072;

struct Jukebox {
    /// The picker screen is up; ambient music stays quiet until it closes.
    menu: bool,
    /// A manual (jukebox) track is selected and starting/playing.
    active: bool,
    source: u8,
    track: u8,
    mode: u8,
    // Soundtrack (XA) manual playback.
    xa_playing: bool,
    next_poll: u32,
    // Audio CD (CD-DA) playback.
    cd_phase: u8,
    cd_first: u8,
    cd_last: u8,
    cd_seen_playing: bool,
    cd_next_poll: u32,
    cd_step: u8,
    // XA stall detection: the head stopped advancing (disc pulled/read fault).
    last_elapsed: u32,
    stall: u8,
}

struct Music {
    phase: Phase,
    files: [Option<File>; FILES],
    player: Player,
    rng: LcgRng,
    /// MUSIC slider, percent.
    volume: u8,
    /// Vblank at which the next song may be picked (Waiting).
    until: u32,
    /// Vblank at which the current song started, and when to ask the drive next.
    started: u32,
    next_poll: u32,
    track: u8,
    /// What the last pick was for: nothing yet 0, the title screen 1, a world 2.
    picked: u8,
    /// The last delay set, in vblanks.
    delay: u32,
    /// Vblank of the last receipt write.
    #[allow(dead_code)]
    published: u32,
    plays: u32,
    failures: u32,
    /// A soundtrack stream failed: ask for the game disc until it can play.
    need_disc: bool,
    last_elapsed: u32,
    stall: u8,
    /// The last title-selected song finished naturally (consume once).
    title_ended: bool,
    /// A title pick at music volume 0 is waiting out the chosen piece's
    /// nominal duration before it counts as ended (for title attract).
    silent_title: bool,
    jb: Jukebox,
}

// SAFETY: the only holder of the CD token after boot; the sound bank loader's
// SectorReader has finished with the drive by the time `init` returns, and
// nothing reads the disc once a song can play.
static mut MUSIC: Music = Music {
    phase: Phase::Off,
    files: [None; FILES],
    player: Player::new(unsafe { Cd::steal() }),
    rng: LcgRng::new(0x4D55_5349),
    volume: 100,
    until: 0,
    started: 0,
    next_poll: 0,
    track: NO_TRACK,
    picked: 0,
    delay: 0,
    published: 0,
    plays: 0,
    failures: 0,
    need_disc: false,
    last_elapsed: 0,
    stall: 0,
    title_ended: false,
    silent_title: false,
    jb: Jukebox {
        menu: false,
        active: false,
        source: SRC_GAME,
        track: 0,
        mode: MODE_ONCE,
        xa_playing: false,
        next_poll: 0,
        cd_phase: CD_IDLE,
        cd_first: 1,
        cd_last: 1,
        cd_seen_playing: false,
        cd_next_poll: 0,
        cd_step: 0,
        last_elapsed: 0,
        stall: 0,
    },
};
const NO_TRACK: u8 = 255;

psx_telemetry::receipts! {
/// Read-only music receipt for the journeys: magic, version, byte length,
/// phase (off 0, waiting 1, playing 2, not yet scheduled 3), piece (255 none),
/// what the last pick was for (title 1, world 2), the slider percent, the
/// vblanks left until the next pick, pieces started, the drive saw its head
/// inside the file, milliseconds into the piece at the last poll, refused
/// starts, the last delay set in vblanks, and the drive mixer level.
/// Gameplay never reads this block.
#[used]
#[no_mangle]
pub static mut VOXIDE_MUSIC_STATE: [u32; 16] = [
    u32::from_le_bytes(*b"VMUS"),
    1,
    64,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
}

fn m() -> &'static mut Music {
    // SAFETY: single-threaded; no interrupt handler touches the music state.
    unsafe { &mut MUSIC }
}

/// True while a failed disc stream is waiting for the game disc to come back.
#[inline]
pub fn disc_missing() -> bool {
    m().need_disc
}

/// Ask for the disc back when streaming failed (missing disc or read fault).
#[inline(never)]
#[optimize(size)]
pub fn draw_disc_notice(font: &FontAtlas, y: i16) {
    if !m().need_disc {
        return;
    }
    let s = "REINSERT GAME DISC";
    let x = (crate::SCREEN_W as i16 - s.len() as i16 * 8) / 2;
    crate::text_now(font, x, y, s, (0xFF, 0xD0, 0x60));
}

/// The slider percent from the settings record. Safe before `init`.
pub fn set_volume_pct(percent: i32) {
    let now = interrupts::vblank_count();
    let x = m();
    x.volume = percent.clamp(0, 100) as u8;
    x.player
        .set_volume(plan::mixer_level(x.volume), plan::mixer_level(x.volume));
    if x.phase == Phase::Off {
        return;
    }
    if x.volume == 0 {
        x.need_disc = false;
        if x.phase == Phase::Playing {
            if x.picked == 1 && x.track != NO_TRACK {
                // On the title, a muted piece still runs out its remaining
                // nominal time before attract mode can trigger.
                let remain = length_ms(x.track).saturating_sub(x.player.elapsed_millis());
                x.player.stop();
                x.last_elapsed = 0;
                x.stall = 0;
                x.track = NO_TRACK;
                x.silent_title = true;
                let d = ms_to_vblanks(remain.max(1));
                wait(now, d);
            } else {
                // Java stops a song the slider takes to zero, and the delay to
                // the next one starts.
                stop_song(now);
            }
        }
    } else if x.silent_title {
        // Raised from zero while a silent title pick was waiting: start a real
        // title piece now instead of letting the silent timer end it.
        x.silent_title = false;
        start(true);
        return;
    }
    publish();
}

pub fn volume_pct() -> i32 {
    m().volume as i32
}

/// Root names of the CD demo files, scanned once at boot.
const CD_DEMO_NAMES: [&str; 8] = [
    "DEMO1.VXD",
    "DEMO2.VXD",
    "DEMO3.VXD",
    "DEMO4.VXD",
    "DEMO5.VXD",
    "DEMO6.VXD",
    "DEMO7.VXD",
    "DEMO8.VXD",
];
/// Boot-cached extents of the root's CD demos (at most 8).
static mut CD_DEMO_LBA: [u32; 8] = [0; 8];
static mut CD_DEMO_SIZE: [u32; 8] = [0; 8];
static mut CD_DEMO_COUNT: usize = 0;

/// Number of `DEMO<n>.VXD` files found on the game disc at boot.
#[inline]
pub fn cd_demo_count() -> usize {
    unsafe { CD_DEMO_COUNT }
}

/// `(lba, size)` of cached CD demo `i`, if present.
#[inline]
pub fn cd_demo_extent(i: usize) -> Option<(u32, u32)> {
    unsafe {
        if i < CD_DEMO_COUNT && CD_DEMO_SIZE[i] != 0 {
            Some((CD_DEMO_LBA[i], CD_DEMO_SIZE[i]))
        } else {
            None
        }
    }
}

/// Find the song file on the disc and switch the SPU's CD input on. Call
/// once at boot after `sfx::init` (which resets the SPU) and before the first
/// `tick`.
#[inline(never)]
#[optimize(size)]
pub fn init() {
    let x = m();
    x.files = find_song_files();
    // The SPU's CD input at full level; the drive mixer carries the slider.
    psx_spu::set_cd_volume(CdVolume::MAX, CdVolume::MAX);
    psx_spu::enable_cd_audio(true);
    if x.files.iter().all(Option::is_none) {
        tty::println("music: no MUSIC<n>.XA on the disc; no music");
        publish();
        return;
    }
    x.phase = Phase::Idle;
    x.player
        .set_volume(plan::mixer_level(x.volume), plan::mixer_level(x.volume));
    publish();
}

/// The song files' places in the root directory, looked up by name so no LBA
/// is baked in.
fn find_song_files() -> [Option<File>; FILES] {
    let mut files = [None; FILES];
    // The reader owns the drive until `stop`; the music player does not run
    // yet, and the sound bank's own reader has finished.
    // SAFETY: a token is a logic guard (psx_io::periph); see above.
    let mut reader = SectorReader::with_cd(unsafe { Cd::steal() });
    let mut sector = [0u32; SECTOR_WORDS];
    if !reader.prepare() {
        return files;
    }
    // One root-directory pass finds both the songs and DEMO<n>.VXD.
    let mut names = [""; FILES + 8];
    let mut k = 0;
    while k < FILES {
        names[k] = SONG_NAMES[k];
        k += 1;
    }
    let mut d = 0;
    while d < 8 {
        names[FILES + d] = CD_DEMO_NAMES[d];
        d += 1;
    }
    let mut found = [None; FILES + 8];
    iso::find_in_root(
        &mut sector,
        |lba, into| read_sector(&mut reader, lba, into),
        &names,
        &mut found,
    );
    let mut count = 0usize;
    d = 0;
    while d < 8 {
        if let Some((lba, size)) = found[FILES + d] {
            if size != 0 {
                unsafe {
                    CD_DEMO_LBA[count] = lba;
                    CD_DEMO_SIZE[count] = size;
                }
                count += 1;
            }
        }
        d += 1;
    }
    unsafe { CD_DEMO_COUNT = count };
    let mut n = 0;
    while n < FILES {
        files[n] = found[n].map(|(lba, size)| {
            File::from_directory_entry(lba, size, n as u8 + 1, DriveSpeed::Single)
        });
        n += 1;
    }
    files
}

/// One sector read, kept out of line.
#[inline(never)]
fn read_sector(reader: &mut SectorReader, lba: u32, sector: &mut [u32; SECTOR_WORDS]) -> bool {
    reader.read_at(lba, sector)
}

/// Stop/park the scheduler and wait for the drive to be free before a CD demo
/// data read. Ambient scheduling resumes when `enter_world` is called after
/// the file is in memory.
#[inline(never)]
#[optimize(size)]
pub fn park_for_disc_read() {
    let now = interrupts::vblank_count();
    let x = m();
    x.need_disc = false;
    x.title_ended = false;
    x.silent_title = false;
    x.jb.menu = false;
    jb_stop(x, now, false);
    if x.phase == Phase::Playing {
        x.player.stop();
    }
    if x.player.is_playing() || x.player.is_stopping() {
        x.player.stop_and_wait();
    }
    x.phase = if x.files.iter().any(Option::is_some) {
        Phase::Idle
    } else {
        Phase::Off
    };
}

/// The title-selected song finished naturally: consume-once event for the
/// title attract path.
#[inline]
pub fn take_title_ended() -> bool {
    let x = m();
    let ended = x.title_ended;
    x.title_ended = false;
    ended
}

/// Whether the drive currently answers as the game disc (no audio CD).
#[inline]
pub fn disc_is_game() -> bool {
    matches!(disc_state(), DiscState::Game) && !m().need_disc
}

/// What is in the optical drive right now, as far as the jukebox cares.
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum DiscState {
    Missing,
    /// The game data disc (one track): the built-in soundtrack can play.
    Game,
    /// An audio CD with tracks `first..=last`: only its tracks can play.
    Audio(u8, u8),
}

/// Look at the drive for the jukebox picker: distinguish the game disc, an
/// audio CD and an empty tray without touching a stream that is still
/// stopping or playing.
#[inline(never)]
#[optimize(size)]
pub fn disc_state() -> DiscState {
    let x = m();
    if (x.jb.active && x.jb.source == SRC_CD)
        || x.player.is_stopping()
        || x.player.is_playing()
    {
        if x.jb.active && x.jb.source == SRC_CD {
            return if x.jb.cd_last > 1 && x.jb.cd_last >= x.jb.cd_first {
                DiscState::Audio(x.jb.cd_first, x.jb.cd_last)
            } else {
                DiscState::Missing
            };
        }
        // A running/stopping XA stream is coming from the game disc.
        return DiscState::Game;
    }
    let mut cd = unsafe { Cd::steal() };
    let Some(r) = cd.try_command(0x13, &[], CD_SPINS) else {
        return DiscState::Missing;
    };
    let b = r.bytes();
    if b.len() < 3 {
        return DiscState::Missing;
    }
    let first = bcd_to_bin(b[1]);
    let last = bcd_to_bin(b[2]);
    if first == 0 || last < first {
        return DiscState::Missing;
    }
    if last > 1 {
        x.jb.cd_first = first;
        x.jb.cd_last = last;
        DiscState::Audio(first, last)
    } else {
        DiscState::Game
    }
}

fn start_wait(x: &mut Music, now: u32, vblanks: u32) {
    x.phase = Phase::Waiting;
    x.until = now.wrapping_add(vblanks);
    x.delay = vblanks;
}

#[inline(never)]
#[optimize(size)]
fn resume_ambient(x: &mut Music, now: u32) {
    if x.phase != Phase::Off {
        let d = game_delay(&mut x.rng);
        start_wait(x, now, d);
    }
}

#[inline(never)]
#[optimize(size)]
fn start_manual_xa(x: &mut Music, now: u32, track: u8) -> bool {
    let song = &TRACKS[track as usize];
    let ok = match x.files[song.file as usize - 1] {
        Some(file) => x.player.play(file.song(song.channel), false).is_ok(),
        None => false,
    };
    if ok {
        x.jb.xa_playing = true;
        x.jb.next_poll = now.wrapping_add(POLL_VBLANKS);
        x.jb.last_elapsed = 0;
        x.jb.stall = 0;
        x.need_disc = false;
        x.plays += 1;
    } else {
        x.jb.xa_playing = false;
        x.failures += 1;
        x.need_disc = true;
    }
    ok
}

#[inline(never)]
#[optimize(size)]
fn cd_pause_now() {
    let mut cd = unsafe { Cd::steal() };
    let _ = cd.try_pause_until_complete(4_000_000);
}

#[inline(never)]
#[optimize(size)]
fn jb_begin_cd(x: &mut Music, now: u32, track: u8, last: u8) {
    x.need_disc = false;
    x.jb.track = track;
    x.jb.cd_last = last;
    x.jb.cd_seen_playing = false;
    x.jb.cd_step = 0;
    x.jb.cd_next_poll = now.wrapping_add(2);
    x.jb.cd_phase = CD_STARTING;
}

#[inline(never)]
#[optimize(size)]
fn jb_stop(x: &mut Music, now: u32, resume: bool) {
    if x.jb.active {
        if x.jb.source == SRC_CD && x.jb.cd_phase != CD_IDLE {
            cd_pause_now();
        }
        if x.jb.source == SRC_GAME && x.jb.xa_playing {
            x.player.stop();
        }
    }
    x.jb.active = false;
    x.jb.xa_playing = false;
    x.jb.cd_phase = CD_IDLE;
    x.jb.last_elapsed = 0;
    x.jb.stall = 0;
    if resume && !x.jb.menu {
        resume_ambient(x, now);
    }
}

#[inline(never)]
#[optimize(size)]
fn jb_cd_finished(x: &mut Music, now: u32) {
    cd_pause_now();
    x.jb.cd_phase = CD_IDLE;
    let track = x.jb.track;
    let last = x.jb.cd_last;
    if x.jb.mode == MODE_LOOP {
        jb_begin_cd(x, now, track, last);
    } else if x.jb.mode == MODE_ALL && track < last {
        jb_begin_cd(x, now, track + 1, last);
    } else {
        jb_stop(x, now, true);
    }
}

/// The jukebox picker opened: quiet the ambient scheduler until it closes.
#[inline]
pub fn jukebox_menu_open() {
    let x = m();
    x.jb.menu = true;
    if x.phase == Phase::Playing {
        x.player.stop();
    }
    if x.phase != Phase::Off {
        x.phase = Phase::Idle;
    }
}

/// The picker closed; ambient scheduling resumes if no manual track is active.
#[inline]
pub fn jukebox_menu_close() {
    let now = interrupts::vblank_count();
    let x = m();
    x.jb.menu = false;
    if !x.jb.active {
        x.need_disc = false;
        resume_ambient(x, now);
    }
}

/// What the jukebox is playing as (source, track): 0 game soundtrack index or 1
/// CD track number in `track`.
#[inline]
pub fn jukebox_playing() -> Option<(u8, u8)> {
    let x = m();
    if x.jb.active {
        Some((x.jb.source, x.jb.track))
    } else {
        None
    }
}

#[inline]
pub fn jukebox_set_mode(mode: u8) {
    m().jb.mode = mode;
}

/// Play a selected soundtrack piece or audio CD track in the chosen mode.
#[inline(never)]
#[optimize(size)]
pub fn jukebox_play(source: u8, track: u8, mode: u8) {
    let now = interrupts::vblank_count();
    let x = m();
    if x.jb.active && x.jb.source == SRC_CD && x.jb.cd_phase != CD_IDLE {
        cd_pause_now();
    }
    if x.jb.active && x.jb.source == SRC_GAME && x.jb.xa_playing {
        x.player.stop();
    }
    if x.phase == Phase::Playing {
        x.player.stop();
    }
    if x.phase != Phase::Off {
        x.phase = Phase::Idle;
    }
    x.jb.active = true;
    x.jb.source = source;
    x.jb.track = track;
    x.jb.mode = mode;
    x.jb.xa_playing = false;
    x.jb.cd_phase = CD_IDLE;
    if source == SRC_GAME {
        if !start_manual_xa(x, now, track) {
            jb_stop(x, now, true);
        }
    } else {
        x.need_disc = false;
        x.jb.cd_phase = CD_WAIT_STOP;
        x.player.stop();
    }
}

/// Stop the jukebox track and let the ambient scheduler resume after its delay.
#[inline(never)]
#[optimize(size)]
pub fn jukebox_stop() {
    let now = interrupts::vblank_count();
    let x = m();
    x.need_disc = false;
    if x.jb.active || x.jb.menu {
        jb_stop(x, now, true);
    }
}

#[inline(never)]
#[optimize(size)]
fn jukebox_tick(x: &mut Music, now: u32) {
    if !x.jb.active {
        return;
    }
    if x.jb.source == SRC_GAME {
        if !x.jb.xa_playing {
            return;
        }
        if (now.wrapping_sub(x.jb.next_poll) as i32) >= 0 {
            let event = x.player.poll();
            let length = length_ms(x.jb.track);
            let elapsed = x.player.elapsed_millis();
            if elapsed == x.jb.last_elapsed {
                x.jb.stall = x.jb.stall.saturating_add(1);
            } else {
                x.jb.last_elapsed = elapsed;
                x.jb.stall = 0;
            }
            if x.jb.stall >= 3 {
                x.player.stop();
                x.failures += 1;
                x.need_disc = true;
                jb_stop(x, now, false);
                return;
            }
            if event == Event::Finished || elapsed >= length {
                if x.jb.mode == MODE_LOOP {
                    let t = x.jb.track;
                    start_manual_xa(x, now, t);
                } else if x.jb.mode == MODE_ALL && (x.jb.track as usize) + 1 < TRACKS.len() {
                    x.jb.track += 1;
                    let t = x.jb.track;
                    start_manual_xa(x, now, t);
                } else {
                    jb_stop(x, now, true);
                }
            } else {
                let step = if length - elapsed <= END_WINDOW_MS {
                    POLL_END_VBLANKS
                } else {
                    POLL_VBLANKS
                };
                x.jb.next_poll = now.wrapping_add(step);
            }
        }
        return;
    }
    match x.jb.cd_phase {
        CD_IDLE => {}
        CD_WAIT_STOP => {
            if x.player.is_stopping() || x.player.is_playing() {
                return;
            }
            let (first, last) = (x.jb.cd_first, x.jb.cd_last);
            if first == 0 || last < first || last <= 1 {
                jb_stop(x, now, true);
            } else {
                let t = x.jb.track;
                jb_begin_cd(x, now, t, last);
            }
        }
        CD_STARTING => {
            if (now.wrapping_sub(x.jb.cd_next_poll) as i32) >= 0 {
                let track = x.jb.track;
                let step = x.jb.cd_step;
                let mut cd = unsafe { Cd::steal() };
                let ok = match step {
                    0 => cd.try_set_mode(MODE_CDDA, CD_SPINS).is_some(),
                    1 => cd.try_unmute(CD_SPINS).is_some(),
                    _ => cd.try_play_track(track, CD_SPINS).is_some(),
                };
                let _ = cd.try_status(CD_SPINS);
                if ok {
                    x.jb.cd_step = step + 1;
                    x.jb.cd_next_poll = now.wrapping_add(2);
                    if x.jb.cd_step == 3 {
                        x.jb.cd_phase = CD_PLAYING;
                        x.jb.cd_seen_playing = false;
                        x.jb.cd_next_poll = now.wrapping_add(15);
                    }
                }
            }
        }
        CD_PLAYING => {
            if (now.wrapping_sub(x.jb.cd_next_poll) as i32) >= 0 {
                let track = x.jb.track;
                let mut cd = unsafe { Cd::steal() };
                let status = cd
                    .try_status(CD_SPINS)
                    .map(|r| r.bytes().first().copied().unwrap_or(0));
                let track_now = cd
                    .try_command(0x11, &[], CD_SPINS)
                    .and_then(|r| r.bytes().first().copied())
                    .map(bcd_to_bin);
                if status.map_or(false, |s| s & STAT_PLAYING != 0) {
                    x.jb.cd_seen_playing = true;
                }
                let track_changed = x.jb.cd_seen_playing
                    && track_now.map_or(false, |t| t != 0 && t != track);
                let stopped = x.jb.cd_seen_playing
                    && (status.is_none() || status.map_or(false, |s| s & STAT_PLAYING == 0));
                if track_changed || stopped {
                    jb_cd_finished(x, now);
                    return;
                }
                x.jb.cd_next_poll = now.wrapping_add(15);
            }
        }
        _ => {}
    }
}

/// The title screen is up: the menu song starts immediately (the one screen
/// that should not wait, unlike Java's 1 to 30 second menu delay).
#[inline(never)]
pub fn enter_title() {
    let now = interrupts::vblank_count();
    let x = m();
    x.need_disc = false;
    x.title_ended = false;
    x.silent_title = false;
    x.jb.menu = false;
    jb_stop(x, now, false);
    if x.phase == Phase::Off {
        return;
    }
    if x.phase == Phase::Playing {
        x.player.stop();
    }
    x.rng = LcgRng::new(0x4D55_5349 ^ now);
    wait(now, 0);
    publish();
}

/// A world is loading: the menu song stops, and the first game song waits out
/// the same 10 to 20 minute gap as the songs after it. The seed is the time
/// since boot, which the player's own pace through the menus makes different
/// every session.
#[inline(never)]
pub fn enter_world() {
    let now = interrupts::vblank_count();
    let x = m();
    x.need_disc = false;
    x.title_ended = false;
    x.silent_title = false;
    x.jb.menu = false;
    jb_stop(x, now, false);
    if x.phase == Phase::Off {
        return;
    }
    if x.phase == Phase::Playing {
        x.player.stop();
    }
    x.rng = LcgRng::new(0x4D55_5349 ^ now.rotate_left(7));
    let d = game_delay(&mut x.rng);
    wait(now, d);
    publish();
}

fn wait(now: u32, vblanks: u32) {
    let x = m();
    start_wait(x, now, vblanks);
}

/// A song is over (or was stopped): the next one comes after the game delay.
fn stop_song(now: u32) {
    let x = m();
    x.player.stop();
    x.last_elapsed = 0;
    x.stall = 0;
    x.silent_title = false;
    let d = game_delay(&mut x.rng);
    wait(now, d);
}

fn game_delay(rng: &mut LcgRng) -> u32 {
    if LAB {
        5 * 60 + rng.below(5 * 60)
    } else {
        plan::delay_vblanks(plan::GAME_DELAY, rng.next_mixed())
    }
}

/// How long a piece plays: its length in the file.
fn length_ms(track: u8) -> u32 {
    if LAB {
        LAB_LENGTH_MS
    } else {
        TRACKS[track as usize].length_ms
    }
}

/// Nominal duration of a piece in 60 Hz VBlanks.
fn ms_to_vblanks(ms: u32) -> u32 {
    ((ms * 60 + 999) / 1000).max(1)
}

/// True when the next song is due and the running screen should `start` it.
#[inline]
pub fn pick_due() -> bool {
    let x = m();
    x.phase == Phase::Waiting && (interrupts::vblank_count().wrapping_sub(x.until) as i32) >= 0
}

/// Pick a piece (for the title screen or a world) and start it.
#[inline(never)]
#[optimize(size)]
pub fn start(title: bool) {
    let now = interrupts::vblank_count();
    let x = m();
    let track = plan::pick(x.rng.next_mixed());
    x.title_ended = false;
    x.picked = if title { 1 } else { 2 };
    x.silent_title = false;
    if x.volume == 0 {
        // Java asks the sound engine to play it, which plays nothing at zero
        // volume. On the title, run out the chosen piece's nominal length so
        // the title-song-end attract event still fires; in a world the song
        // counts as over immediately and the game delay starts again.
        x.track = NO_TRACK;
        if title {
            x.silent_title = true;
            let d = ms_to_vblanks(length_ms(track as u8));
            wait(now, d);
        } else {
            let d = game_delay(&mut x.rng);
            wait(now, d);
        }
        publish();
        return;
    }
    let song = &TRACKS[track];
    let played = match x.files[song.file as usize - 1] {
        Some(file) => x.player.play(file.song(song.channel), false).is_ok(),
        None => false,
    };
    match played {
        true => {
            x.phase = Phase::Playing;
            x.track = track as u8;
            x.started = now;
            x.next_poll = now.wrapping_add(POLL_VBLANKS);
            x.last_elapsed = 0;
            x.stall = 0;
            x.need_disc = false;
            x.plays += 1;
        }
        false => {
            x.failures += 1;
            x.track = NO_TRACK;
            x.need_disc = true;
            wait(now, RETRY_VBLANKS);
        }
    }
    publish();
}

/// Once a frame, from the loop that is running (title or world).
#[inline]
pub fn tick() {
    let x = m();
    // A stop sends the Pause without waiting for the drive (a Pause out of a read takes
    // about eight frames); one look a frame completes it, whatever the phase.
    x.player.poll_stop();
    let now = interrupts::vblank_count();
    jukebox_tick(x, now);
    if x.silent_title
        && x.phase == Phase::Waiting
        && (now.wrapping_sub(x.until) as i32) >= 0
    {
        x.silent_title = false;
        x.title_ended = true;
        stop_song(now);
        publish();
        return;
    }
    if x.phase == Phase::Off || x.phase == Phase::Idle {
        return;
    }
    if x.phase == Phase::Playing && (now.wrapping_sub(x.next_poll) as i32) >= 0 {
        poll(now);
    } else {
        publish_due(x, now);
    }
}

/// Write the receipt again when it is `RECEIPT_VBLANKS` old (a build with the receipts only).
#[inline(always)]
#[optimize(size)]
#[inline(never)]
fn publish_due(x: &mut Music, now: u32) {
    psx_telemetry::receipts! {
        if now.wrapping_sub(x.published) >= RECEIPT_VBLANKS {
            publish();
        }
    }
    let _ = (x, now);
}

#[inline(never)]
fn poll(now: u32) {
    let x = m();
    let event = x.player.poll();
    let length = length_ms(x.track);
    let elapsed = x.player.elapsed_millis();
    if elapsed == x.last_elapsed {
        x.stall = x.stall.saturating_add(1);
    } else {
        x.last_elapsed = elapsed;
        x.stall = 0;
    }
    if x.stall >= 3 {
        x.player.stop();
        x.failures += 1;
        x.need_disc = true;
        x.track = NO_TRACK;
        x.last_elapsed = 0;
        x.stall = 0;
        wait(now, RETRY_VBLANKS);
    } else if event == Event::Finished || elapsed >= length {
        if x.picked == 1 {
            x.title_ended = true;
        }
        stop_song(now);
    } else {
        let step = if length - elapsed <= END_WINDOW_MS {
            POLL_END_VBLANKS
        } else {
            POLL_VBLANKS
        };
        x.next_poll = now.wrapping_add(step);
    }
    publish();
}

#[inline(always)]
#[optimize(size)]
#[inline(never)]
fn publish() {
    psx_telemetry::receipts! {
    let x = m();
    let now = interrupts::vblank_count();
    x.published = now;
    let left = if x.phase == Phase::Waiting {
        (x.until.wrapping_sub(now) as i32).max(0) as u32
    } else {
        0
    };
    let state = [
        u32::from_le_bytes(*b"VMUS"),
        1,
        64,
        match x.phase {
            Phase::Off => 0,
            Phase::Waiting => 1,
            Phase::Playing => 2,
            Phase::Idle => 3,
        },
        x.track as u32,
        x.picked as u32,
        x.volume as u32,
        left,
        x.plays,
        x.player.is_streaming() as u32,
        x.player.elapsed_millis(),
        x.failures,
        x.delay,
        plan::mixer_level(x.volume) as u32,
        0,
        0,
    ];
    // SAFETY: a plain store of the receipt; nothing else writes it.
    unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(VOXIDE_MUSIC_STATE), state) };
    }
}
