//! Purring Cat Studios boot intro, adapted from PCSLOGO2000.sb3.
//!
//! The Scratch project's timeline, in 60 Hz VBlanks:
//! * 0..6.0 s: black screen, a white cat-face silhouette with black features
//!   grows from 0.1% to 34.1% (170 30 Hz steps), then grows by 50% a step for
//!   the last ten steps until it fills the screen.
//! * 6.0..6.4 s: the backdrop snaps to white and the cat hides.
//! * 6.4..8.4 s: the full "PURRING CAT STUDIOS" logo holds on white.
//! * 8.4..9.23 s: the logo fades to white (ghost effect 4 a step, 25 steps).
//! * 9.23..9.53 s: a short white-to-black fade hands over to the original
//!   project's Bonnie Studios credit splash.
//!
//! The soundtrack (`INTRO.XA`, from the project's WAV) streams from the disc
//! through the drive's XA decoder, like the game music. A fresh Cross, Circle
//! or Start after the first 8 frames skips the intro and stops the song.
//!
//! The code and textures live in boot-only sections (like psx-splash): once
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
/// Index 0 transparent, 1 white, 2 near-black. The logo is drawn from index 1
/// tinted from black to white, so the same palette serves both textures.
const PALETTE: [u16; 4] = [0x0000, 0x7FFF, 0x0421, 0x0000];
const NEUTRAL: (u8, u8, u8) = (0x80, 0x80, 0x80);

const BLACK_FRAMES: i32 = 360; // 6.0 s at 60 Hz
const GAP_FRAMES: i32 = 24; // 0.4 s white
const LOGO_FRAMES: i32 = 120; // 2.0 s
const FADE_FRAMES: i32 = 50; // 25 30 Hz steps of ghost +4
const OUT_FRAMES: i32 = 18; // 0.3 s white -> black handover
const TOTAL: i32 = BLACK_FRAMES + GAP_FRAMES + LOGO_FRAMES + FADE_FRAMES + OUT_FRAMES;

const SKIP_GRACE: i32 = 8;
const SKIP: u16 = button::CROSS | button::CIRCLE | button::START;
const VBLANK_SPINS: u32 = 4_000_000;
/// Cat face percent in Q12 (0.1% = 410, 0.2% = 819).
const CAT_START_Q12: i32 = 410;
const CAT_STEP_Q12: i32 = 819;
const CAT_STOP_Q12: i32 = 34 * 4096;
const CAT_MAX_TICK: i32 = 180;

/// Decode one RLE row into `out`; returns true when it filled the row.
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
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.upload_rows")]
fn upload_rows(
    page_y: u16,
    halfwords_wide: u16,
    raw_bytes: usize,
    rows: usize,
    data: &[u8],
    lengths: &[u8],
) {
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
        let mut i = 0;
        while i < raw_bytes {
            buf[i] = 0;
            i += 1;
        }
        decode_row(src, &mut buf[..raw_bytes]);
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

/// Upload both 4bpp textures into the page psx-splash later reuses, and the CLUT.
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.upload")]
fn upload_art() {
    upload_rows(
        TPAGE.y(),
        introdata::CAT_W,
        introdata::CAT_ROW_BYTES,
        introdata::CAT_H as usize,
        &introdata::CAT_DATA,
        &introdata::CAT_ROW_LEN,
    );
    upload_rows(
        TPAGE.y() + introdata::CAT_H,
        introdata::LOGO_W,
        introdata::LOGO_ROW_BYTES,
        introdata::LOGO_H as usize,
        &introdata::LOGO_DATA,
        &introdata::LOGO_ROW_LEN,
    );
    psx_vram::upload_16bpp(VramRect::new(CLUT.x(), CLUT.y(), 4, 1), &PALETTE);
}

/// Find INTRO.XA in the root directory and return its first song.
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

/// Start the intro soundtrack at the user's MUSIC volume. None when the disc
/// has no INTRO.XA.
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.start_audio")]
fn start_audio() -> Option<Player> {
    let song = find_song()?;
    psx_spu::set_cd_volume(CdVolume::MAX, CdVolume::MAX);
    psx_spu::enable_cd_audio(true);
    let mut player = Player::new(unsafe { Cd::steal() });
    let level = crate::music_plan::mixer_level(crate::music::volume_pct() as u8);
    player.set_volume(level, level);
    if player.play(song, false).is_err() {
        player.stop_and_wait();
        return None;
    }
    Some(player)
}

/// Size of the cat face in Q12 percent after `tick` 30 Hz steps.
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.cat_size")]
fn cat_size(tick: i32) -> i32 {
    let mut size = CAT_START_Q12;
    let mut n = 0;
    while n < tick && n < CAT_MAX_TICK {
        if size <= CAT_STOP_Q12 {
            size += CAT_STEP_Q12;
        } else {
            size += size / 2;
        }
        n += 1;
    }
    size
}

/// Draw the cat face at `size_q12` percent, clipped to the screen and with its
/// UVs adjusted so the GPU never sees a coordinate outside its 11-bit range.
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.draw_cat")]
fn draw_cat(gpu: &mut Gpu, size_q12: i32) {
    if size_q12 <= 0 {
        return;
    }
    let w = size_q12 * 198 / 409600;
    let h = size_q12 * 180 / 409600;
    if w <= 0 || h <= 0 {
        return;
    }
    let left = 160 - w / 2;
    let top = 120 - h / 2;
    let right = left + w;
    let bottom = top + h;
    let x0 = left.max(0);
    let y0 = top.max(0);
    let x1 = right.min(320);
    let y1 = bottom.min(240);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let uw = i32::from(introdata::CAT_U);
    let vh = i32::from(introdata::CAT_V);
    let u0 = ((x0 - left) * uw / w) as u8;
    let u1 = ((x1 - left) * uw / w) as u8;
    let v0 = ((y0 - top) * vh / h) as u8;
    let v1 = ((y1 - top) * vh / h) as u8;
    let material = TextureMaterial::opaque(CLUT.uv_word(), TPAGE.uv_word(0), NEUTRAL);
    gpu.draw(&QuadTexturedMaterial::with_material(
        [
            (x0 as i16, y0 as i16),
            (x1 as i16, y0 as i16),
            (x0 as i16, y1 as i16),
            (x1 as i16, y1 as i16),
        ],
        [(u0, v0), (u1, v0), (u0, v1), (u1, v1)],
        material,
    ));
}

/// Draw the full logo over the white background, tinted from black (`tint`
/// 0) to invisible white (0x80).
#[cfg_attr(target_arch = "mips", link_section = ".text.boot_only.voxide_intro.draw_logo")]
fn draw_logo(gpu: &mut Gpu, tint: u8) {
    if tint >= 0x80 {
        return;
    }
    let x0 = introdata::LOGO_X;
    let y0 = introdata::LOGO_Y;
    let x1 = x0 + introdata::LOGO_U as i16;
    let y1 = y0 + introdata::LOGO_V as i16;
    let v0 = introdata::CAT_H;
    let v1 = v0 + introdata::LOGO_V as u16;
    let material =
        TextureMaterial::opaque(CLUT.uv_word(), TPAGE.uv_word(0), (tint, tint, tint));
    gpu.draw(&QuadTexturedMaterial::with_material(
        [(x0, y0), (x1, y0), (x0, y1), (x1, y1)],
        [(0, v0 as u8), (introdata::LOGO_U, v0 as u8), (0, v1 as u8), (introdata::LOGO_U, v1 as u8)],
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
    // music's 6 s swell lands on the white flash instead of after it.
    let mut skip = false;
    if let Some(player) = audio.as_mut() {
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

        if let Some(player) = audio.as_mut() {
            let _ = player.poll();
        }

        if frame < BLACK_FRAMES {
            buffers.clear(gpu, (0, 0, 0));
            let tick = frame / 2;
            draw_cat(gpu, cat_size(tick));
        } else if frame < BLACK_FRAMES + GAP_FRAMES {
            buffers.clear(gpu, (255, 255, 255));
        } else if frame < BLACK_FRAMES + GAP_FRAMES + LOGO_FRAMES {
            buffers.clear(gpu, (255, 255, 255));
            draw_logo(gpu, 0);
        } else if frame < BLACK_FRAMES + GAP_FRAMES + LOGO_FRAMES + FADE_FRAMES {
            buffers.clear(gpu, (255, 255, 255));
            let step = (frame - (BLACK_FRAMES + GAP_FRAMES + LOGO_FRAMES)) / 2;
            let tint = (step * 0x80 / 25) as u8;
            draw_logo(gpu, tint);
        } else {
            let left = TOTAL - frame;
            let grey = ((left * 255) / OUT_FRAMES).clamp(0, 255) as u8;
            buffers.clear(gpu, (grey, grey, grey));
        }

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
    // the game's music lookup. The remaining tail of the track is silent.
    if let Some(mut player) = audio {
        player.stop_and_wait();
    }
}
