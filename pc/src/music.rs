//! PC soundtrack scheduling and jukebox playback, using the shared music plan
//! and track table. The committed MUSIC<n>.XA files are decoded on demand to
//! temporary WAV files and played through SDL2_mixer.

use crate::audio::{self, Audio};
use crate::music_plan as plan;
use crate::musicdata::TRACKS;
use crate::rng::LcgRng;
use std::path::PathBuf;

pub const SRC_GAME: u8 = 0;
pub const SRC_CD: u8 = 1;
pub const MODE_ONCE: u8 = 0;
pub const MODE_LOOP: u8 = 1;
pub const MODE_ALL: u8 = 2;
const RETRY_TICKS: u64 = 600;

#[derive(Copy, Clone, PartialEq, Eq)]
enum Phase {
    Off,
    Idle,
    Waiting,
    Playing,
}

pub struct Music {
    phase: Phase,
    dir: Option<PathBuf>,
    rng: LcgRng,
    volume: u8,
    until: u64,
    track: usize,
    jb_active: bool,
    jb_track: u8,
    jb_mode: u8,
    jb_source: u8,
    jb_menu: bool,
    title_mode: bool,
    title_ended: bool,
    last_path: Option<PathBuf>,
}

impl Music {
    pub fn new() -> Self {
        let dir = audio::find_assets_dir().map(|d| d.join("music")).filter(|d| d.join("MUSIC1.XA").exists());
        Self {
            phase: if dir.is_some() { Phase::Idle } else { Phase::Off },
            dir,
            rng: LcgRng::new(0x4D55_5349),
            volume: 100,
            until: 0,
            track: 0,
            jb_active: false,
            jb_track: 0,
            jb_mode: MODE_ONCE,
            jb_source: SRC_GAME,
            jb_menu: false,
            title_mode: true,
            title_ended: false,
            last_path: None,
        }
    }

    pub fn available(&self) -> bool {
        self.dir.is_some()
    }

    pub fn volume_pct(&self) -> i32 {
        self.volume as i32
    }

    pub fn set_volume(&mut self, audio: &mut Audio, pct: i32, now: u64) {
        self.volume = pct.clamp(0, 100) as u8;
        audio.set_music_volume(self.volume as i32);
        if self.volume == 0 {
            if self.phase == Phase::Playing || self.jb_active {
                audio.music_stop();
                self.jb_active = false;
                self.last_path = None;
                let d = self.game_delay();
                self.wait_now(now, d);
            }
        }
    }

    fn game_delay(&mut self) -> u64 {
        plan::delay_vblanks(plan::GAME_DELAY, self.rng.next_mixed()) as u64
    }

    fn wait_now(&mut self, now: u64, delay: u64) {
        if self.phase != Phase::Off {
            self.phase = Phase::Waiting;
            self.until = now.wrapping_add(delay);
        }
    }

    fn stop_current(&mut self, audio: &mut Audio) {
        audio.music_stop();
        if let Some(p) = self.last_path.take() {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn enter_title(&mut self, audio: &mut Audio, now: u64) {
        self.title_mode = true;
        self.title_ended = false;
        self.stop_current(audio);
        self.jb_active = false;
        self.jb_menu = false;
        if self.phase == Phase::Off {
            return;
        }
        self.rng = LcgRng::new(0x4D55_5349_u32 ^ now as u32);
        self.wait_now(now, 0);
    }

    pub fn enter_world(&mut self, audio: &mut Audio, now: u64) {
        self.title_mode = false;
        self.title_ended = false;
        self.stop_current(audio);
        self.jb_active = false;
        self.jb_menu = false;
        if self.phase == Phase::Off {
            return;
        }
        self.rng = LcgRng::new((0x4D55_5349_u32 ^ now as u32).rotate_left(7));
        let d = self.game_delay();
        self.wait_now(now, d);
    }

    pub fn pick_due(&self, now: u64) -> bool {
        self.phase == Phase::Waiting && now >= self.until && !self.jb_active
    }

    fn play_index(&mut self, audio: &mut Audio, idx: usize, loops: bool) -> bool {
        let Some(dir) = self.dir.clone() else {
            return false;
        };
        let tr = &TRACKS[idx];
        let path = match crate::xa::decode_track_to_wav(&dir, tr.file, tr.channel, tr.length_ms) {
            Ok(p) => p,
            Err(_) => return false,
        };
        let path_s = path.to_string_lossy().to_string();
        if audio.music_play(&path_s, self.volume as i32, loops) {
            self.last_path = Some(path);
            true
        } else {
            let _ = std::fs::remove_file(path);
            false
        }
    }

    pub fn start(&mut self, audio: &mut Audio, now: u64, title: bool) {
        self.title_mode = title;
        let idx = plan::pick(self.rng.next_mixed());
        if self.volume == 0 {
            let d = self.game_delay();
            self.wait_now(now, d);
            return;
        }
        if self.play_index(audio, idx, false) {
            self.phase = Phase::Playing;
            self.track = idx;
        } else {
            self.wait_now(now, RETRY_TICKS);
        }
    }

    /// Called as the game clock advances so a finished piece starts its delay.
    pub fn tick(&mut self, audio: &mut Audio, now: u64) {
        if self.jb_active {
            if !self.jb_loops() && !audio.music_playing() {
                if self.jb_mode == MODE_ALL && (self.jb_track as usize) + 1 < TRACKS.len() {
                    let next = (self.jb_track + 1) as usize;
                    if self.play_index(audio, next, false) {
                        self.jb_track = next as u8;
                        return;
                    }
                }
                self.jb_active = false;
                self.last_path = None;
                let d = self.game_delay();
                self.wait_now(now, d);
            }
            return;
        }
        if self.phase == Phase::Playing && !audio.music_playing() {
            if self.title_mode {
                self.title_ended = true;
            }
            let d = self.game_delay();
            self.wait_now(now, d);
        }
    }

    /// Take the one-shot title-song-end event that drives title attract.
    pub fn take_title_ended(&mut self) -> bool {
        let e = self.title_ended;
        self.title_ended = false;
        e
    }

    fn jb_loops(&self) -> bool {
        self.jb_mode == MODE_LOOP
    }

    pub fn jukebox_menu_open(&mut self, audio: &mut Audio) {
        self.jb_menu = true;
        if self.phase == Phase::Playing {
            audio.music_stop();
            self.last_path = None;
        }
        if self.phase != Phase::Off {
            self.phase = Phase::Idle;
        }
    }

    pub fn jukebox_menu_close(&mut self, _audio: &mut Audio, now: u64) {
        self.jb_menu = false;
        if !self.jb_active && self.phase != Phase::Off {
            let d = self.game_delay();
            self.wait_now(now, d);
        }
    }

    pub fn jukebox_playing(&self) -> Option<(u8, u8)> {
        if self.jb_active {
            Some((self.jb_source, self.jb_track))
        } else {
            None
        }
    }

    pub fn jukebox_set_mode(&mut self, mode: u8) {
        self.jb_mode = mode;
    }
    pub fn jukebox_mode(&self) -> u8 {
        self.jb_mode
    }

    pub fn jukebox_play(&mut self, audio: &mut Audio, track: u8, mode: u8) -> bool {
        if (track as usize) >= TRACKS.len() || self.dir.is_none() {
            return false;
        }
        self.stop_current(audio);
        if self.phase == Phase::Playing {
            self.phase = Phase::Idle;
        }
        self.jb_active = true;
        self.jb_source = SRC_GAME;
        self.jb_track = track;
        self.jb_mode = mode;
        if self.play_index(audio, track as usize, mode == MODE_LOOP) {
            true
        } else {
            self.jb_active = false;
            false
        }
    }

    pub fn jukebox_stop(&mut self, audio: &mut Audio, now: u64) {
        self.stop_current(audio);
        self.jb_active = false;
        if !self.jb_menu && self.phase != Phase::Off {
            let d = self.game_delay();
            self.wait_now(now, d);
        }
    }

    pub fn reset(&mut self, audio: &mut Audio) {
        self.stop_current(audio);
        self.jb_active = false;
        self.jb_menu = false;
        if self.phase != Phase::Off {
            self.phase = Phase::Idle;
        }
    }
}


impl Drop for Music {
    fn drop(&mut self) {
        if let Some(p) = self.last_path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}
