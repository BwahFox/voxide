//! Purring Cat Studios boot intro (PC port of PS1 `intro.rs`).
//!
//! Same timeline and logo mask (`introdata.rs` / `INTRO.XA`): black screen,
//! white logo fades in while zooming from 100% to 102.5%, the soundtrack
//! starts at 0.83 s while the logo zooms to 103.8%, holds for 2 s, then fades
//! out. A fresh key/click after the first 8 frames skips it; the intro is
//! skipped in headless runs.

use crate::audio::Audio;
use crate::introdata;
use crate::render::{rgb, Fb};
use std::path::PathBuf;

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
pub const TOTAL_FRAMES: i32 = FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES + FADE_OUT_FRAMES;
const SKIP_GRACE: i32 = 8;

fn decode_logo_rows() -> Vec<u8> {
    let rows = introdata::LOGO_H as usize;
    let row_bytes = introdata::LOGO_MASK_ROW;
    let mut out = vec![0u8; rows * row_bytes];
    let mut pos = 0usize;
    for (row, len) in introdata::LOGO_ROW_LEN.iter().enumerate().take(rows) {
        let n = *len as usize;
        if pos + n > introdata::LOGO_DATA.len() {
            break;
        }
        let src = &introdata::LOGO_DATA[pos..pos + n];
        pos += n;
        let dst = &mut out[row * row_bytes..(row + 1) * row_bytes];
        let mut ip = 0usize;
        let mut op = 0usize;
        while ip < src.len() && op < row_bytes {
            let h = src[ip];
            ip += 1;
            if h & 0x80 != 0 {
                if ip >= src.len() {
                    break;
                }
                let b = src[ip];
                ip += 1;
                let mut k = 0;
                let n = usize::from(h & 0x7f) + 1;
                while k < n && op < row_bytes {
                    dst[op] = b;
                    op += 1;
                    k += 1;
                }
            } else {
                let mut k = 0;
                let n = usize::from(h) + 1;
                while k < n && op < row_bytes && ip < src.len() {
                    dst[op] = src[ip];
                    ip += 1;
                    op += 1;
                    k += 1;
                }
            }
        }
    }
    out
}

pub fn size_at(frame: i32) -> i32 {
    let step = (frame / 2).min(SIZE_STOP_STEP);
    SIZE_100_Q12 + step * SIZE_STEP_Q12
}

pub fn tint_at(frame: i32) -> u8 {
    if frame < FADE_IN_FRAMES {
        (frame * 0x80 / (FADE_IN_FRAMES - 1)) as u8
    } else if frame < FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES {
        0x80
    } else {
        let out = frame - (FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES);
        (0x80 - (out * 0x80 / (FADE_OUT_FRAMES - 1))) as u8
    }
}

fn draw_logo(fb: &mut Fb, logo: &[u8], size_q12: i32, tint: u8) {
    if tint == 0 || size_q12 <= 0 || logo.is_empty() {
        return;
    }
    let u = i32::from(introdata::LOGO_U);
    let v = i32::from(introdata::LOGO_V);
    let scale = |n: i32| ((n as i64 * size_q12 as i64) / SIZE_100_Q12 as i64) as i32;
    let w = scale(u);
    let h = scale(v);
    if w <= 0 || h <= 0 {
        return;
    }
    let left = 160 - scale(160 - i32::from(introdata::LOGO_X));
    let top = 120 - scale(120 - i32::from(introdata::LOGO_Y));
    let x0 = left.max(0);
    let y0 = top.max(0);
    let x1 = (left + w).min(fb.w as i32);
    let y1 = (top + h).min(fb.h as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let c = ((tint as u32 * 255) / 0x80).min(255) as u8;
    let col = rgb(c, c, c);
    let row_bytes = introdata::LOGO_MASK_ROW;
    let rows = introdata::LOGO_H as usize;
    for sy in y0..y1 {
        let ty = (((sy - top) as i64 * v as i64) / h as i64) as usize;
        if ty >= rows {
            continue;
        }
        let row = &logo[ty * row_bytes..(ty + 1) * row_bytes];
        for sx in x0..x1 {
            let tx = (((sx - left) as i64 * u as i64) / w as i64) as usize;
            if tx < u as usize {
                let bit = (row[tx >> 3] >> (tx & 7)) & 1;
                if bit != 0 {
                    fb.put(sx, sy, col);
                }
            }
        }
    }
}

fn decode_intro_audio() -> Option<PathBuf> {
    let assets = crate::audio::find_assets_dir()?;
    let src = assets.join("intro").join("INTRO.XA");
    let (rate, mut pcm) = crate::xa::decode_channel_file(&src, 0).ok()?;
    // INTRO.json: 122441 stereo frames, 3.239 s at 37800 Hz.
    let max_frames = ((3239u64 * rate as u64) / 1000) as usize;
    let max_samples = max_frames * 2;
    if pcm.len() > max_samples {
        pcm.truncate(max_samples);
    }
    if pcm.is_empty() {
        return None;
    }
    let dst = std::env::temp_dir().join(format!("voxide-pc-intro-{}.wav", std::process::id()));
    crate::xa::write_wav(&dst, rate, &pcm).ok()?;
    Some(dst)
}

pub struct Intro {
    logo: Vec<u8>,
    audio_path: Option<PathBuf>,
    frame: f32,
    volume: i32,
    unmuted: bool,
}

impl Intro {
    pub fn new(audio: &mut Audio, volume_pct: i32) -> Self {
        let logo = decode_logo_rows();
        let audio_path = decode_intro_audio();
        let volume = volume_pct.clamp(0, 100);
        if let Some(p) = &audio_path {
            let s = p.to_string_lossy().to_string();
            // Starts muted; unmuted at FADE_IN_FRAMES like the PS1 timeline.
            let _ = audio.music_play(&s, 0, false);
        }
        Self {
            logo,
            audio_path,
            frame: 0.0,
            volume,
            unmuted: false,
        }
    }

    pub fn frame(&self) -> i32 {
        self.frame as i32
    }

    pub fn can_skip(&self) -> bool {
        self.frame() > SKIP_GRACE
    }

    /// Advance by wall-clock seconds; returns true when the intro is over.
    pub fn update(&mut self, dt: f32, audio: &mut Audio) -> bool {
        self.frame += dt * 60.0;
        let f = self.frame as i32;
        if f >= FADE_IN_FRAMES && !self.unmuted {
            self.unmuted = true;
            audio.set_music_volume(self.volume);
        }
        f >= TOTAL_FRAMES
    }

    pub fn draw(&self, fb: &mut Fb) {
        fb.clear(rgb(0, 0, 0));
        let f = self.frame as i32;
        draw_logo(fb, &self.logo, size_at(f), tint_at(f));
    }

    pub fn finish(&mut self, audio: &mut Audio) {
        audio.music_stop();
        if let Some(p) = self.audio_path.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intro_timeline_matches_ps1() {
        assert_eq!(TOTAL_FRAMES, 244);
        assert_eq!(tint_at(0), 0);
        assert_eq!(tint_at(FADE_IN_FRAMES - 1), 0x80);
        assert_eq!(tint_at(FADE_IN_FRAMES + SOUND_DELAY_FRAMES + HOLD_FRAMES - 1), 0x80);
        assert_eq!(tint_at(TOTAL_FRAMES - 1), 0);
        assert!(tint_at(TOTAL_FRAMES - 2) < 0x80);
        assert_eq!(size_at(0), SIZE_100_Q12);
        assert_eq!(size_at(200), SIZE_100_Q12 + SIZE_STOP_STEP * SIZE_STEP_Q12);
        assert!(size_at(FADE_IN_FRAMES) > SIZE_100_Q12);
        let logo = decode_logo_rows();
        assert_eq!(logo.len(), introdata::LOGO_H as usize * introdata::LOGO_MASK_ROW);
        assert!(logo.iter().any(|&b| b != 0));
        let mut fb = Fb::new();
        draw_logo(&mut fb, &logo, SIZE_100_Q12, 0x80);
        let white = rgb(255, 255, 255);
        assert!(fb.px.iter().any(|&p| p == white));
    }

    #[test]
    fn decodes_intro_xa_audio() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (rate, pcm) =
            crate::xa::decode_channel_file(&root.join("assets/intro/INTRO.XA"), 0).unwrap();
        assert_eq!(rate, 37_800);
        assert!(pcm.len() > 200_000);
        assert!(pcm.iter().any(|&s| s != 0));
    }
}
