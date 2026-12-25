//! Host SPU register file and 512 KiB sound RAM.
//!
//! The unmodified `psx-spu` algorithms run on top of this: register writes
//! land here, DMA channel 4 and manual-write bursts copy into `RAM`, and the
//! host audio backend (when enabled) reads voices from the same state.

use std::sync::Mutex;
use std::sync::OnceLock;
use psx_hw::spu;

const RAM_SIZE: usize = 512 * 1024;
const REG_WINDOW: usize = 0x400; // 0x1f801c00 .. 0x1f802000

struct SpuState {
    regs: [u16; REG_WINDOW / 2],
    ram: Box<[u8; RAM_SIZE]>,
    cursor: usize,
}

impl SpuState {
    fn new() -> Self {
        Self {
            regs: [0; REG_WINDOW / 2],
            ram: Box::new([0; RAM_SIZE]),
            cursor: 0,
        }
    }
}

static STATE: OnceLock<Mutex<SpuState>> = OnceLock::new();

fn state() -> &'static Mutex<SpuState> {
    STATE.get_or_init(|| Mutex::new(SpuState::new()))
}

fn reg_index(addr: u32) -> Option<usize> {
    let off = addr.checked_sub(spu::BASE)? as usize;
    if off + 2 <= REG_WINDOW {
        Some(off / 2)
    } else {
        None
    }
}

pub fn read_reg(addr: u32) -> u16 {
    let s = state().lock().unwrap();
    if addr == spu::SPUSTAT {
        let spucnt = s.regs[reg_index(spu::SPUCNT).unwrap()];
        return spucnt & spu::status::MODE_MASK;
    }
    reg_index(addr).map(|i| s.regs[i]).unwrap_or(0)
}

pub fn write_reg(addr: u32, value: u16) {
    let mut start_voices: Vec<u8> = Vec::new();
    let mut stop_voices: Vec<u8> = Vec::new();
    {
        let mut s = state().lock().unwrap();
        if let Some(i) = reg_index(addr) {
            s.regs[i] = value;
        }
        if addr == spu::TRANSFER_ADDR {
            s.cursor = (value as usize) * 8;
        } else if addr == spu::TRANSFER_DATA {
            let at = s.cursor;
            if at + 2 <= RAM_SIZE {
                s.ram[at] = value as u8;
                s.ram[at + 1] = (value >> 8) as u8;
            }
            s.cursor = (at + 2).min(RAM_SIZE);
        }
        if addr == spu::mask::KEY_ON_LO || addr == spu::mask::KEY_ON_HI {
            let base_voice = if addr == spu::mask::KEY_ON_LO { 0u8 } else { 16u8 };
            for bit in 0..16u32 {
                if value & (1 << bit) != 0 {
                    let v = base_voice + bit as u8;
                    if v < 24 {
                        start_voices.push(v);
                    }
                }
            }
        }
        if addr == spu::mask::KEY_OFF_LO || addr == spu::mask::KEY_OFF_HI {
            let base_voice = if addr == spu::mask::KEY_OFF_LO { 0u8 } else { 16u8 };
            for bit in 0..16u32 {
                if value & (1 << bit) != 0 {
                    let v = base_voice + bit as u8;
                    if v < 24 {
                        stop_voices.push(v);
                    }
                }
            }
        }
        // Silencing a voice by writing both volume registers to zero (the
        // psx-sfx Player tick cutoff) stops its host channel too.
        if addr >= spu::BASE && addr < spu::BASE + 24 * spu::voice::STRIDE {
            let off = addr - spu::BASE;
            let voff = off % spu::voice::STRIDE;
            if voff == spu::voice::VOL_LEFT || voff == spu::voice::VOL_RIGHT {
                let v = (off / spu::voice::STRIDE) as u8;
                let base = spu::voice::base(v as u32);
                let l = reg_index(base + spu::voice::VOL_LEFT)
                    .map(|i| s.regs[i])
                    .unwrap_or(1);
                let r = reg_index(base + spu::voice::VOL_RIGHT)
                    .map(|i| s.regs[i])
                    .unwrap_or(1);
                if l == 0 && r == 0 {
                    stop_voices.push(v);
                }
            }
        }
    }
    for v in stop_voices {
        voxide_host::stop_sfx_voice(v);
    }
    for v in start_voices {
        play_voice(v);
    }
}

fn adpcm_pred(old: i32, older: i32, filter: i32) -> i32 {
    let (f0, f1) = match filter {
        0 => (0, 0),
        1 => (60, 0),
        2 => (115, -52),
        3 => (98, -55),
        _ => (122, -60),
    };
    (old * f0 + older * f1) >> 6
}

fn play_voice(v: u8) {
    if v >= 24 {
        return;
    }
    let (pitch, start, vol_l, vol_r, samples, looped) = {
        let s = state().lock().unwrap();
        let base = spu::voice::base(v as u32);
        let ridx = |offset: u32| -> u16 {
            reg_index(base + offset).map(|i| s.regs[i]).unwrap_or(0)
        };
        let vol_l = ridx(spu::voice::VOL_LEFT) as i16;
        let vol_r = ridx(spu::voice::VOL_RIGHT) as i16;
        let pitch = ridx(spu::voice::PITCH) as u32 & 0x3fff;
        let start = (ridx(spu::voice::START_ADDR) as usize) * 8;
        // Decode 16-byte ADPCM blocks from SPU RAM until the END flag (bit 0)
        // or a defensive bound. The block after a sample's audio is its
        // self-looping silent tail; END stops us there.
        let mut out: Vec<i16> = Vec::new();
        let mut at = start;
        let mut old = 0i32;
        let mut older = 0i32;
        let mut blocks = 0usize;
        let mut loop_start: Option<usize> = None;
        let mut looped = false;
        while at + 16 <= RAM_SIZE && blocks < 8000 {
            let hdr = s.ram[at];
            let flags = s.ram[at + 1];
            if flags & 0x04 != 0 {
                loop_start = Some(at);
            }
            let shift = (hdr & 0x0f) as i32;
            let shift = if shift > 12 { 9 } else { shift };
            let filter = ((hdr >> 4) as i32).min(4);
            for i in 0..14usize {
                let byte = s.ram[at + 2 + i];
                for half in 0..2 {
                    let nib = if half == 0 { byte & 0x0f } else { byte >> 4 } as i32;
                    let t = (nib ^ 8) - 8;
                    let sample = ((t << (12 - shift)) + adpcm_pred(old, older, filter))
                        .clamp(-32768, 32767);
                    older = old;
                    old = sample;
                    out.push(sample as i16);
                }
            }
            let block_at = at;
            at += 16;
            blocks += 1;
            if flags & 0x01 != 0 {
                if flags & 0x02 != 0
                    && loop_start.is_some_and(|ls| ls < block_at)
                {
                    looped = true;
                }
                break;
            }
        }
        (pitch.max(1), start, vol_l, vol_r, out, looped)
    };
    let vol = ((vol_l.abs().max(vol_r.abs()) as i32) * 128 / 0x3fff).clamp(0, 128);
    if samples.is_empty() || vol == 0 {
        voxide_host::stop_sfx_voice(v);
        return;
    }
    // Resample from the hardware's 44100*pitch/4096 playback rate to WAV 44100.
    let step = pitch as f64 / 4096.0;
    let out_len = ((samples.len() as f64) / step).ceil() as usize;
    let out_len = out_len.min(44100 * 6);
    let mut pcm = Vec::with_capacity(out_len * 2);
    let mut pos = 0.0f64;
    for _ in 0..out_len {
        let idx = pos as usize;
        if idx >= samples.len() {
            break;
        }
        let frac = pos - idx as f64;
        let a = samples[idx] as f64;
        let b = if idx + 1 < samples.len() { samples[idx + 1] as f64 } else { a };
        let v = (a + (b - a) * frac) as i16;
        pcm.push(v);
        pcm.push(v);
        pos += step;
    }
    let tag = format!("spu-{start}-{pitch}");
    voxide_host::play_sfx_voice(v, &tag, 44100, &pcm, vol, looped);
}

/// DMA channel 4 write: source words land as little-endian bytes at the
/// current transfer cursor and advance it.
pub fn dma_write_words(words: &[u32]) {
    let mut s = state().lock().unwrap();
    for &w in words {
        let at = s.cursor;
        if at + 4 <= RAM_SIZE {
            s.ram[at..at + 4].copy_from_slice(&w.to_le_bytes());
        }
        s.cursor = (at + 4).min(RAM_SIZE);
    }
}

pub fn ram_snapshot() -> Vec<u8> {
    state().lock().unwrap().ram.to_vec()
}

pub fn read_ram(at: usize, out: &mut [u8]) -> bool {
    let s = state().lock().unwrap();
    if at >= RAM_SIZE {
        return false;
    }
    let n = out.len().min(RAM_SIZE - at);
    out[..n].copy_from_slice(&s.ram[at..at + n]);
    true
}
