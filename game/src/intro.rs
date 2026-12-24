//! Purring Cat Studios boot intro, adapted from PCSLOGO2001.sb3.
//!
//! The Scratch project's timeline, in 60 Hz VBlanks (Scratch runs at 30 Hz,
//! so each step is two VBlanks):
//! * 0..0.83 s: black screen; the white "PURRING CAT STUDIOS" logo fades in
//!   from transparent (ghost effect 100 -> 0, 25 steps) while the sprite
//!   slowly zooms from 100% to 102.5% (size +0.1% a step).
//! * 0.83 s: the project's own `Purring Cat Studios` MP3 starts, the back-
//!   drop is set to black and the logo zooms on for 0.4 s to about 103.8%.
//! * 1.23..3.23 s: the logo holds.
//! * 3.23..4.07 s: the logo fades out (ghost effect 0 -> 100, 25 steps) on
//!   black, synced to the end of the 3.24 s MP3.
//!
//! The soundtrack (`INTRO.XA`, cooked from the project's non-copyrighted MP3)
//! streams from the disc through the drive's XA decoder, like the game music.
//! A fresh Cross, Circle or Start after the first 8 frames skips the intro and
//! stops the song.
//!
//! The code and texture live in boot-only sections (like psx-splash): once
//! the intro returns they are free for the stack to reuse, so the intro costs
//! no resident RAM. It reuses the VRAM columns psx-splash clears afterwards.

use crate::introdata;
use psx_display::Brightness;
use psx_gpu::display::{DoubleBuffer, Resolution};
use psx_gpu::material::TextureMaterial;
use psx_gpu::prim::QuadTexturedMaterial;
use psx_gpu::Gpu;
use psx_io::cd::xa::{DriveSpeed, File, Player};
use psx_io::iso;
use psx_io::periph::Cd;
use psx_pack::cd::{SectorReader, SECTOR_WORDS};
use psx_pad::button;
use psx_spu::CdVolume;
use psx_vram::{Clut, TextureDepth, TexturePage, VramRect};

const TPAGE: TexturePage = TexturePage::new(896, 0, TextureDepth::Bit4);
const CLUT: Clut = Clut::new(768, 256);
/// Index 0 transparent, 1 white. The logo is drawn from index 1 tinted from
/// black (invisible on the black backdrop) to white.
const PALETTE: [u16; 4] = [0x0000, 0x7FFF, 0x0421, 0x0000];

/// Scratch's 100% sprite size in Q12 (100 * 4096).
const SIZE_100_Q12: i32 = 100 * 4096;
/// One 30 Hz Scratch step of `change size by 0.1`: 0.1 * 4096, rounded.
const SIZE_STEP_Q12: i32 = 410;
/// The second Scratch script is stopped after 38 steps, leaving size 103.8%.
const SIZE_STOP_STEP: i32 = 38;

const FADE_IN_FRAMES: i32 = 50; // 25 30 Hz steps of ghost -4
const SOUND_DELAY_FRAMES: i32 = 24; // 0.4 s wait after sound_play
const HOLD_FRAMES: i32 = 120; // 2.0 s hold
const FADE_OUT_FRAMES: i32 = 50; // 25 30 Hz steps of ghost +4
const TOTAL: i32 =
    FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES + FADE_OUT_FRAMES; // 4.07 s

const SKIP_GRACE: i32 = 8;
const SKIP: u16 = button::CROSS | button::CIRCLE | button::START;
const VBLANK_SPINS: u32 = 4_000_000;

/// Decode one RLE row into `out`; returns true when it filled the row.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.decode_row")]
fn decode_row(src: &[u8], out: &mut [u8]) -> bool {
    let mut ip = 0usize;
    let mut op = 0usize;
    while ip < src.len() {
        let h = src[ip];
        ip += 1;
        if h & 0x80 != 0 {
            if ip >= src.len() {
                return false;
            }
            let b = src[ip];
            ip += 1;
            let n = usize::from(h & 0x7f) + 1;
            let mut k = 0;
            while k < n && op < out.len() {
                out[op] = b;
                op += 1;
                k += 1;
            }
        } else {
            let n = usize::from(h) + 1;
            let mut k = 0;
            while k < n && op < out.len() && ip < src.len() {
                out[op] = src[ip];
                ip += 1;
                op += 1;
                k += 1;
            }
        }
    }
    op == out.len()
}

/// Upload one compressed-row texture into VRAM, one row at a time.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.upload_rows")]
fn upload_rows(
    page_y: u16,
    halfwords_wide: u16,
    mask_row: usize,
    raw_bytes: usize,
    rows: usize,
    data: &[u8],
    lengths: &[u8],
) {
    let mut mask = [0u8; 32];
    let mut buf = [0u8; 128];
    let mut pos = 0usize;
    let mut row = 0usize;
    while row < rows {
        let n = usize::from(lengths[row]);
        if pos + n > data.len() {
            break;
        }
        let src = &data[pos..pos + n];
        pos += n;
        decode_row(src, &mut mask[..mask_row]);
        let mut x = 0usize;
        let mut o = 0usize;
        while x < raw_bytes * 2 {
            let mut lo = 0u8;
            let mut hi = 0u8;
            let mut k = 0usize;
            while k < 4 {
                let bit = x + k;
                let v = (mask[bit >> 3] >> (bit & 7)) & 1;
                if k < 2 {
                    lo |= v << (k * 4);
                } else {
                    hi |= v << ((k - 2) * 4);
                }
                k += 1;
            }
            buf[o] = lo;
            buf[o + 1] = hi;
            o += 2;
            x += 4;
        }
        psx_vram::upload_bytes(
            VramRect::new(
                TPAGE.x(),
                page_y + row as u16,
                halfwords_wide,
                1,
            ),
            &buf[..raw_bytes],
        );
        row += 1;
    }
}

/// Upload the logo texture into the page psx-splash later reuses, and the CLUT.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.upload")]
fn upload_art() {
    upload_rows(
        TPAGE.y(),
        introdata::LOGO_W,
        introdata::LOGO_MASK_ROW,
        introdata::LOGO_ROW_BYTES,
        introdata::LOGO_H as usize,
        &introdata::LOGO_DATA,
        &introdata::LOGO_ROW_LEN,
    );
    psx_vram::upload_16bpp(VramRect::new(CLUT.x(), CLUT.y(), 4, 1), &PALETTE);
}

/// Find INTRO.XA in the root directory and return its first song.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.find_song")]
fn find_song() -> Option<psx_io::cd::xa::Song> {
    let mut reader = SectorReader::with_cd(unsafe { Cd::steal() });
    let mut sector = [0u32; SECTOR_WORDS];
    if !reader.prepare() {
        return None;
    }
    let mut found = [None];
    let ok = iso::find_in_root(
        &mut sector,
        |lba, into| read_sector(&mut reader, lba, into),
        &["INTRO.XA"],
        &mut found,
    );
    if !ok {
        return None;
    }
    let (lba, size) = found[0]?;
    let file = File::from_directory_entry(lba, size, 1, DriveSpeed::Single);
    Some(file.song(0))
}

/// One sector read, out of line so the ISO lookup closure stays small.
#[inline(never)]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.read_sector")]
fn read_sector(reader: &mut SectorReader, lba: u32, sector: &mut [u32; SECTOR_WORDS]) -> bool {
    reader.read_at(lba, sector)
}

/// Start the intro soundtrack at the user's MUSIC volume. It starts muted:
/// the project plays the sound only after the 0.83 s fade-in, so the caller
/// unmutes it when the timeline reaches that point. None when the disc has no
/// INTRO.XA.
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.start_audio")]
fn start_audio() -> Option<(Player, u8)> {
    let song = find_song()?;
    psx_spu::set_cd_volume(CdVolume::MAX, CdVolume::MAX);
    psx_spu::enable_cd_audio(true);
    let mut player = Player::new(unsafe { Cd::steal() });
    let level = crate::music_plan::mixer_level(crate::music::volume_pct() as u8);
    player.set_volume(0, 0);
    if player.play(song, false).is_err() {
        player.stop_and_wait();
        return None;
    }
    Some((player, level))
}

/// Draw the full white logo on the black backdrop, scaled by the Scratch
/// sprite size (`size_q12`, where 100% is `SIZE_100_Q12`) and tinted from
/// black (invisible, 0) to white (0x80).
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.draw_logo")]
fn draw_logo(gpu: &mut Gpu, size_q12: i32, tint: u8) {
    if tint == 0 || size_q12 <= 0 {
        return;
    }
    let u = i32::from(introdata::LOGO_U);
    let v = i32::from(introdata::LOGO_V);
    let scale = |n: i32| n * size_q12 / SIZE_100_Q12;
    let w = scale(u);
    let h = scale(v);
    if w <= 0 || h <= 0 {
        return;
    }
    // The costume's Scratch pivot puts its top-left at LOGO_X/LOGO_Y at 100%
    // and scales the logo about the stage centre.
    let left = 160 - scale(160 - i32::from(introdata::LOGO_X));
    let top = 120 - scale(120 - i32::from(introdata::LOGO_Y));
    let x0 = left.max(0) as i16;
    let y0 = top.max(0) as i16;
    let x1 = (left + w).min(320) as i16;
    let y1 = (top + h).min(240) as i16;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let material =
        TextureMaterial::opaque(CLUT.uv_word(), TPAGE.uv_word(0), (tint, tint, tint));
    gpu.draw(&QuadTexturedMaterial::with_material(
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)],
        [
            (0, 0),
            (introdata::LOGO_U, 0),
            (0, introdata::LOGO_V),
            (introdata::LOGO_U, introdata::LOGO_V),
        ],
        material,
    ));
}

/// Play the Purring Cat Studios intro until it ends or is skipped. Any audio
/// started is stopped before returning, leaving the drive quiet for the
/// Bonnie Studios splash and the game's music lookup.
#[inline(never)]
#[cfg_attr(target_arch = "mips", optimize(size))]
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.play")]
pub fn play(gpu: &mut Gpu, buffers: &mut DoubleBuffer, brightness: Brightness) {
    upload_art();
    gpu.wait_idle();
    let mut audio = start_audio();
    // The drive takes a moment to seek to INTRO.XA and start decoding. Hold
    // the black first frame until the song is actually streaming, so the
    // project's 0.4 s wait + 2 s hold + fade lands on a started decode (the
    // player is still muted during the 0.83 s fade-in).
    let mut skip = false;
    if let Some((player, _)) = audio.as_mut() {
        let mut wait = 0u32;
        let mut wait_prev = crate::read_pad().buttons;
        while !player.is_streaming() && wait < 60 {
            let now = crate::read_pad().buttons;
            if wait > SKIP_GRACE as u32 && now.is_held(SKIP) && !wait_prev.is_held(SKIP) {
                skip = true;
                break;
            }
            wait_prev = now;
            let _ = player.poll();
            if player.is_streaming() {
                break;
            }
            buffers.clear(gpu, (0, 0, 0));
            if let Some(overlay) = brightness.overlay(Resolution::R320X240) {
                gpu.draw(&overlay);
            }
            gpu.wait_idle();
            if !psx_rt::interrupts::try_wait_vblank(VBLANK_SPINS) {
                break;
            }
            buffers.swap(gpu);
            wait += 1;
        }
    }
    let mut previous = crate::read_pad().buttons;
    let mut frame: i32 = 0;
    while !skip && frame < TOTAL {
        let now = crate::read_pad().buttons;
        if frame > SKIP_GRACE && now.is_held(SKIP) && !previous.is_held(SKIP) {
            break;
        }
        previous = now;

        if let Some((player, level)) = audio.as_mut() {
            let _ = player.poll();
            if frame == FADE_IN_FRAMES {
                player.set_volume(*level, *level);
            }
        }

        buffers.clear(gpu, (0, 0, 0));
        let step = (frame / 2).min(SIZE_STOP_STEP);
        let size_q12 = SIZE_100_Q12 + step * SIZE_STEP_Q12;
        let tint = if frame < FADE_IN_FRAMES {
            (frame * 0x80 / (FADE_IN_FRAMES - 1)) as u8
        } else if frame < FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES {
            0x80
        } else {
            let out = frame - (FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES);
            0x80 - (out * 0x80 / (FADE_OUT_FRAMES - 1)) as u8
        };
        draw_logo(gpu, size_q12, tint);

        if let Some(overlay) = brightness.overlay(Resolution::R320X240) {
            gpu.draw(&overlay);
        }
        gpu.wait_idle();
        if !psx_rt::interrupts::try_wait_vblank(VBLANK_SPINS) {
            break;
        }
        buffers.swap(gpu);
        frame += 1;
    }
    // Stop the song and hand the drive back quiet for the credit splash and
    // the game's music lookup.
    if let Some((mut player, _)) = audio {
        player.stop_and_wait();
    }
}
