//! Convert legacy VXDM v1 demos to the current v2 format.
//!
//! Converted sticks use `PROFILE_RAW_AXES`: the v1 raw quantised axes are
//! passed through the chosen deadzones once and stored as exact signed
//! deadzone-scaled vectors (`left_x, left_y, right_x, right_y` as i8), which
//! playback feeds straight to gameplay. This avoids the semantic direction/
//! speed codec's rounding, which accumulated drift on long v1 recordings.
//!
//! Usage: `demo-convert [--move-dz N] [--look-dz N] <demo.vxd | card.mcd>...`
//! `--card` style `.mcd`/`.mcr` images convert every hidden `VXDEMO` file in
//! place; standalone `.VXD` files convert in place. Already-v2 demos are left
//! untouched.

use psx_mc::{Card, RamCard, CARD_SIZE};
use voxide_tools::demo::{self, encode_sim_run, scale_stick, FrameState, SimEncoder};

const V1_HEADER: usize = 40;
const DEMO_TITLE: &str = "VOXIDE DEMO";

struct V1Header {
    flags: u16,
    frame_count: u32,
    sim_ticks: u32,
    input_len: u16,
    audio_len: u16,
    snapshot_len: u32,
    world_name: [u8; 8],
    slot: u8,
}

fn get_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn get_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn fnv(header: &[u8], body: &[u8], hdr_len: usize) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for (i, &b) in header.iter().take(hdr_len).enumerate() {
        let b = if (24..28).contains(&i) { 0 } else { b };
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    for &b in body {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn parse_v1(data: &[u8]) -> Result<V1Header, String> {
    if data.len() < V1_HEADER || &data[..4] != b"VXDM" {
        return Err("not a VXDM demo".into());
    }
    if get_u16(data, 4) != 1 {
        return Err(format!("not VXDM v1 (version {})", get_u16(data, 4)));
    }
    let flags = get_u16(data, 6);
    if flags & !0x1F != 0 {
        return Err("unknown v1 header flags".into());
    }
    let frame_count = get_u32(data, 8);
    let sim_ticks = get_u32(data, 12);
    let input_len = get_u16(data, 16);
    let audio_len = get_u16(data, 18);
    let snapshot_len = get_u32(data, 20);
    let checksum = get_u32(data, 24);
    let mut world_name = [0u8; 8];
    world_name.copy_from_slice(&data[28..36]);
    let slot = data[36];
    if slot >= 99 || data[37] != 0 || data[38] != 0 || data[39] != 0 {
        return Err("bad v1 header reserved bytes".into());
    }
    let total = V1_HEADER
        .checked_add(input_len as usize)
        .and_then(|v| v.checked_add(audio_len as usize))
        .and_then(|v| v.checked_add(snapshot_len as usize))
        .ok_or("v1 length overflow")?;
    if total != data.len() {
        return Err(format!("v1 length mismatch: header {total}, file {}", data.len()));
    }
    if snapshot_len == 0 {
        return Err("v1 has no snapshot".into());
    }
    if fnv(&data[..V1_HEADER], &data[V1_HEADER..], V1_HEADER) != checksum {
        return Err("v1 checksum mismatch".into());
    }
    Ok(V1Header {
        flags,
        frame_count,
        sim_ticks,
        input_len,
        audio_len,
        snapshot_len,
        world_name,
        slot,
    })
}

fn read_uleb(input: &[u8], at: &mut usize) -> Option<u32> {
    let mut v: u32 = 0;
    let mut shift = 0u32;
    let mut n = 0usize;
    loop {
        let b = *input.get(*at)?;
        *at += 1;
        n += 1;
        if n > 5 {
            return None;
        }
        let low = (b & 0x7f) as u32;
        if shift == 28 && low > 0x0f {
            return None;
        }
        v |= low << shift;
        if b & 0x80 == 0 {
            if n > 1 && b == 0 {
                return None;
            }
            return Some(v);
        }
        shift += 7;
    }
}

fn decode_v1(input: &[u8], frame_count: u32, sim_ticks: u32) -> Result<Vec<(u16, [u8; 4], u8)>, String> {
    let mut at = 0usize;
    let mut prev_buttons = 0u16;
    let mut prev_sticks = [0x80u8; 4];
    let mut prev_sim = 1u8;
    let mut skip = 0u32;
    let mut pending: Option<(u16, [u8; 4], u8)> = None;
    let mut out = Vec::with_capacity(frame_count as usize);
    let mut ticks = 0u32;
    for frame in 0..frame_count {
        if pending.is_none() && at < input.len() {
            let Some(s) = read_uleb(input, &mut at) else {
                return Err(format!("bad skip varint at frame {frame}"));
            };
            let Some(&mask) = input.get(at) else {
                return Err(format!("truncated event at frame {frame}"));
            };
            at += 1;
            if mask & 0xC0 != 0 || s >= frame_count - frame {
                return Err(format!("bad event header at frame {frame}"));
            }
            let mut buttons = prev_buttons;
            let mut sticks = prev_sticks;
            let mut sim_n = prev_sim;
            if mask & 1 != 0 {
                if at + 2 > input.len() {
                    return Err(format!("truncated buttons at frame {frame}"));
                }
                buttons ^= get_u16(input, at);
                at += 2;
            }
            for i in 0..4 {
                if mask & (1 << (i + 1)) != 0 {
                    let Some(&b) = input.get(at) else {
                        return Err(format!("truncated stick at frame {frame}"));
                    };
                    sticks[i] = b;
                    at += 1;
                }
            }
            if mask & 0x20 != 0 {
                let Some(&b) = input.get(at) else {
                    return Err(format!("truncated sim_n at frame {frame}"));
                };
                sim_n = b;
                at += 1;
            }
            pending = Some((buttons, sticks, sim_n));
            skip = s;
        }
        let st = if pending.is_some() {
            if skip > 0 {
                skip -= 1;
                (prev_buttons, prev_sticks, prev_sim)
            } else {
                let st = pending.take().unwrap();
                prev_buttons = st.0;
                prev_sticks = st.1;
                prev_sim = st.2;
                st
            }
        } else {
            (prev_buttons, prev_sticks, prev_sim)
        };
        ticks = ticks.wrapping_add(st.2 as u32);
        out.push(st);
    }
    if at != input.len() || pending.is_some() || skip != 0 || ticks != sim_ticks {
        return Err(format!(
            "v1 stream mismatch (at {at}/{}, pending {}, skip {skip}, ticks {ticks}/{sim_ticks})",
            input.len(),
            pending.is_some()
        ));
    }
    Ok(out)
}

fn convert_v1(data: &[u8], move_dz: i16, look_dz: i16) -> Result<(Vec<u8>, V1Header), String> {
    let h = parse_v1(data)?;
    let input = &data[V1_HEADER..V1_HEADER + h.input_len as usize];
    let audio = &data[V1_HEADER + h.input_len as usize
        ..V1_HEADER + h.input_len as usize + h.audio_len as usize];
    let snapshot = &data[V1_HEADER + h.input_len as usize + h.audio_len as usize..];
    if snapshot.len() != h.snapshot_len as usize {
        return Err("v1 snapshot length mismatch".into());
    }
    let frames = decode_v1(input, h.frame_count, h.sim_ticks)?;
    if !demo::validate_audio(audio, h.frame_count) {
        return Err("v1 audio table invalid".into());
    }
    let mut events = vec![0u8; frames.len() * 16 + 16];
    let mut enc = demo::Encoder::new();
    let mut sim_enc = SimEncoder::new();
    let mut sim = Vec::new();
    let mut run_buf = [0u8; 6];
    for &(buttons, sticks, sim_n) in &frames {
        // v1 recordings fed the quantised centred raw stick through the
        // deadzone at gameplay time. Apply that deadzone here and store the
        // exact signed scaled axes (PROFILE_RAW_AXES), so converted playback
        // reproduces the same integer vectors with no semantic rounding drift.
        let left = scale_stick(sticks[0] as i16 - 128, sticks[1] as i16 - 128, move_dz);
        let right = scale_stick(sticks[2] as i16 - 128, sticks[3] as i16 - 128, look_dz);
        let st = FrameState::from_scaled_axes(
            buttons,
            left.0,
            left.1,
            right.0,
            right.1,
            sim_n as u32,
        );
        if !enc.push(&mut events, st) {
            return Err("converted event stream overflow".into());
        }
        if let Some((value, run)) = sim_enc.push(st.sim_n) {
            let n = encode_sim_run(value, run, &mut run_buf);
            sim.extend_from_slice(&run_buf[..n]);
        }
    }
    if let Some((value, run)) = sim_enc.finish() {
        let n = encode_sim_run(value, run, &mut run_buf);
        sim.extend_from_slice(&run_buf[..n]);
    }
    events.truncate(enc.len);
    if events.len() > u16::MAX as usize || sim.len() > u16::MAX as usize {
        return Err("converted input exceeds v2 header limits".into());
    }
    let total = demo::HEADER_LEN + events.len() + sim.len() + audio.len() + snapshot.len();
    let mut out = vec![0u8; total];
    let nh = demo::Header {
        flags: h.flags,
        frame_count: h.frame_count,
        sim_ticks: h.sim_ticks,
        input_len: events.len() as u16,
        sim_len: sim.len() as u16,
        audio_len: h.audio_len,
        snapshot_len: h.snapshot_len,
        checksum: 0,
        world_name: h.world_name,
        slot: h.slot,
        look_speed_x: 100,
        look_speed_y: 100,
        profile_flags: demo::PROFILE_RAW_AXES,
        layout: 0,
    };
    let mut hdr = [0u8; demo::HEADER_LEN];
    demo::write_header(&mut hdr, &nh);
    out[..demo::HEADER_LEN].copy_from_slice(&hdr);
    let mut at = demo::HEADER_LEN;
    out[at..at + events.len()].copy_from_slice(&events);
    at += events.len();
    out[at..at + sim.len()].copy_from_slice(&sim);
    at += sim.len();
    out[at..at + audio.len()].copy_from_slice(audio);
    at += audio.len();
    out[at..at + snapshot.len()].copy_from_slice(snapshot);
    if !demo::seal(&mut out, total) {
        return Err("could not seal converted demo".into());
    }
    if demo::parse_file(&out).is_none() {
        return Err("converted demo failed validation".into());
    }
    Ok((out, h))
}

fn convert_file(path: &std::path::Path, move_dz: i16, look_dz: i16) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if data.len() >= 6 && &data[..4] == b"VXDM" && get_u16(&data, 4) == demo::VERSION {
        if demo::parse_file(&data).is_some() {
            println!("{}: already v2 ({} bytes)", path.display(), data.len());
            return Ok(());
        }
        return Err(format!("{}: v2 demo is invalid", path.display()));
    }
    let (out, h) = convert_v1(&data, move_dz, look_dz)?;
    std::fs::write(path, &out).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "{}: v1 -> v2 ({} -> {} bytes, {} frames, slot {})",
        path.display(),
        data.len(),
        out.len(),
        h.frame_count,
        h.slot
    );
    Ok(())
}

fn convert_card(path: &std::path::Path, move_dz: i16, look_dz: i16) -> Result<(), String> {
    let image = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if image.len() != CARD_SIZE {
        return Err(format!("{}: not a 128 KiB card image", path.display()));
    }
    let ram = RamCard::from_image(&image).map_err(|e| format!("{}: {e:?}", path.display()))?;
    let mut card = Card::new(ram);
    let mut list = [psx_mc::Entry {
        name: [0; psx_mc::MAX_NAME_LEN + 1],
        name_len: 0,
        blocks: 0,
    }; psx_mc::DATA_BLOCKS];
    let n = card
        .list(&mut list)
        .map_err(|e| format!("{}: list: {e:?}", path.display()))?;
    let mut converted = 0usize;
    let mut buf = vec![0u8; 65536];
    for e in &list[..n] {
        let name = e.name();
        if !name.starts_with("BESLES-00000VXDEMO") {
            continue;
        }
        let len = card
            .read(&name, &mut buf)
            .map_err(|e| format!("{}: {name}: {e:?}", path.display()))?;
        let data = &buf[..len];
        if len >= 6 && &data[..4] == b"VXDM" && get_u16(data, 4) == demo::VERSION {
            if demo::parse_file(data).is_none() {
                return Err(format!("{}: {name}: existing v2 demo is invalid", path.display()));
            }
            println!("{}: {name} already v2 ({len} bytes, {} blocks)", path.display(), e.blocks);
            continue;
        }
        let (out, h) = convert_v1(data, move_dz, look_dz)
            .map_err(|e| format!("{}: {name}: {e}", path.display()))?;
        match card.write(&name, DEMO_TITLE, &out) {
            Ok(()) => {}
            Err(psx_mc::Error::NoSpace) => card
                .write_in_place(&name, DEMO_TITLE, &out)
                .map_err(|e| format!("{}: {name} write_in_place: {e:?}", path.display()))?,
            Err(e) => return Err(format!("{}: {name} write: {e:?}", path.display())),
        }
        converted += 1;
        println!(
            "{}: {name} v1 -> v2 ({} -> {} bytes, {} blocks, {} frames, slot {})",
            path.display(),
            len,
            out.len(),
            demo::blocks_for_len(out.len()),
            h.frame_count,
            h.slot
        );
    }
    if converted == 0 {
        return Ok(());
    }
    card.validate_filesystem()
        .map_err(|e| format!("{}: card validation: {e:?}", path.display()))?;
    std::fs::write(path, card.into_inner().image())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut move_dz: i16 = 18;
    let mut look_dz: i16 = 12;
    let mut files = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--move-dz" => {
                move_dz = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| {
                        eprintln!("--move-dz needs a number");
                        std::process::exit(2);
                    });
            }
            "--look-dz" => {
                look_dz = args
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| {
                        eprintln!("--look-dz needs a number");
                        std::process::exit(2);
                    });
            }
            "-h" | "--help" => {
                println!("Usage: demo-convert [--move-dz N] [--look-dz N] <demo.vxd | card.mcd>...");
                return;
            }
            other => files.push(std::path::PathBuf::from(other)),
        }
    }
    if files.is_empty() {
        eprintln!("Usage: demo-convert [--move-dz N] [--look-dz N] <demo.vxd | card.mcd>...");
        std::process::exit(2);
    }
    for path in files {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let res = if ext == "mcd" || ext == "mcr" {
            convert_card(&path, move_dz, look_dz)
        } else {
            convert_file(&path, move_dz, look_dz)
        };
        if let Err(e) = res {
            eprintln!("demo-convert: {e}");
            std::process::exit(1);
        }
    }
}
