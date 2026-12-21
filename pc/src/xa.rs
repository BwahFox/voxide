//! Minimal CD-XA ADPCM decoder for the committed `assets/music/MUSIC<n>.XA`
//! files, used by the PC port's native soundtrack playback.

use std::path::{Path, PathBuf};

const RAW_SECTOR_BYTES: usize = 2336;
const FORM2_DATA_BYTES: usize = 2324;
const SECTOR_ADPCM_BYTES: usize = 18 * 128;
const GROUP_BYTES: usize = 128;
const BLOCK_SAMPLES: usize = 28;
const SUBMODE_AUDIO: u8 = 1 << 2;
const CODING_STEREO: u8 = 1;
const FILTERS: [(i32, i32); 4] = [(0, 0), (60, 0), (115, -52), (98, -55)];

#[derive(Copy, Clone, Default)]
struct History {
    old: i32,
    older: i32,
}

fn predict(h: History, filter: usize) -> i32 {
    let (f0, f1) = FILTERS[filter & 3];
    (h.old * f0 + h.older * f1 + 32) >> 6
}

/// Decode one channel of a raw 2336-byte-sector `.XA` file to 16-bit PCM.
/// Returns `(sample_rate, interleaved stereo/mono samples)`.
pub fn decode_channel_file(path: &Path, channel: u8) -> Result<(u32, Vec<i16>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.is_empty() || bytes.len() % RAW_SECTOR_BYTES != 0 {
        return Err(format!(
            "{}: size is not a multiple of {RAW_SECTOR_BYTES} bytes",
            path.display()
        ));
    }
    let mut rate = 37_800u32;
    let mut found = false;
    let mut left: Vec<i16> = Vec::new();
    let mut right: Vec<i16> = Vec::new();
    let mut history = [History::default(); 2];
    for sec in bytes.chunks_exact(RAW_SECTOR_BYTES) {
        let ch = sec[1];
        let submode = sec[2];
        if ch != channel || submode & SUBMODE_AUDIO == 0 {
            continue;
        }
        let coding = sec[3];
        if !found {
            found = true;
            rate = if coding & 4 != 0 { 18_900 } else { 37_800 };
        }
        let data = &sec[8..8 + FORM2_DATA_BYTES];
        for group in data[..SECTOR_ADPCM_BYTES].chunks_exact(GROUP_BYTES) {
            for blk in 0..4 {
                for half in 0..2usize {
                    let header = group[4 + blk * 2 + half];
                    let range = match header & 0xf {
                        r @ 0..=12 => r,
                        _ => 9,
                    };
                    let filter = ((header >> 4) & 3) as usize;
                    for j in 0..BLOCK_SAMPLES {
                        let word = group[16 + j * 4 + blk];
                        let nibble = ((word >> (4 * half)) & 0xf) as i32;
                        let t = (nibble ^ 8) - 8;
                        let h = history[half];
                        let s = ((t << (12 - range)) + predict(h, filter)).clamp(-32768, 32767);
                        history[half] = History { old: s, older: h.old };
                        if half == 0 {
                            left.push(s as i16);
                        } else {
                            right.push(s as i16);
                        }
                    }
                }
            }
        }
    }
    if !found {
        return Err(format!("{}: no audio sectors on channel {channel}", path.display()));
    }
    let frames = left.len().min(right.len());
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        out.push(left[i]);
        out.push(right[i]);
    }
    Ok((rate, out))
}

/// Write mono/stereo 16-bit PCM as a canonical WAV file.
pub fn write_wav(path: &Path, rate: u32, samples: &[i16]) -> Result<(), String> {
    use std::io::Write;
    let data_len = (samples.len() * 2) as u32;
    let mut f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    f.write_all(b"RIFF").map_err(|e| e.to_string())?;
    f.write_all(&(36 + data_len).to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(b"WAVEfmt ").map_err(|e| e.to_string())?;
    f.write_all(&16u32.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&1u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&2u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&rate.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&(rate * 4).to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&4u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&16u16.to_le_bytes()).map_err(|e| e.to_string())?;
    f.write_all(b"data").map_err(|e| e.to_string())?;
    f.write_all(&data_len.to_le_bytes()).map_err(|e| e.to_string())?;
    for s in samples {
        f.write_all(&s.to_le_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Decode `channel` of `file_num` from `music_dir` into a temporary WAV trimmed
/// to `length_ms`, returning its path.
pub fn decode_track_to_wav(
    music_dir: &Path,
    file_num: u8,
    channel: u8,
    length_ms: u32,
) -> Result<PathBuf, String> {
    let src = music_dir.join(format!("MUSIC{file_num}.XA"));
    let (rate, mut pcm) = decode_channel_file(&src, channel)?;
    // The decoded stream is stereo (two samples per frame); trim to the
    // scheduler's piece length with a little tail margin removed.
    let max_frames = ((length_ms as u64 * rate as u64) / 1000) as usize;
    let max_samples = max_frames * 2;
    if pcm.len() > max_samples {
        pcm.truncate(max_samples);
    }
    let dst = std::env::temp_dir().join(format!(
        "voxide-pc-music-{file_num}-{channel}-{}.wav",
        std::process::id()
    ));
    write_wav(&dst, rate, &pcm)?;
    Ok(dst)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_committed_music_channel_to_stereo_pcm() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let xa = root.join("assets/music/MUSIC1.XA");
        let (rate, pcm) = decode_channel_file(&xa, 0).expect("decode MUSIC1 channel 0");
        assert_eq!(rate, 37_800);
        assert!(pcm.len() > 200_000);
        assert!(pcm.iter().any(|&s| s != 0));
    }
}
