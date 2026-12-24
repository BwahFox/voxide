//! Build a CD demo `.VXD` from a VOXS world snapshot and a controller tape.
//!
//! Usage: `make-demo --card card.mcd [--world BESLES-00000VOXIDE01] --tape route.pxtape --out DEMO1.VXD`
//! or `make-demo --snapshot world.voxs --tape route.pxtape --out DEMO1.VXD`.

use std::path::PathBuf;

use psx_mc::{Card, RamCard};
use voxide_tools::demo::{
    self, blocks_for_len, encode_sim_run, seal, write_header, Encoder, FrameState, Header,
    SimEncoder, FLAG_CHEAT_FLY, FLAG_CHEAT_GOD, FLAG_CHEAT_HUD, HEADER_LEN, MAX_SLOTS,
};

const OFF_NAME: usize = 484;
const MAX_DEMO_BYTES: usize = 32_560;

fn fail(msg: &str) -> ! {
    eprintln!("make-demo: {msg}");
    std::process::exit(1);
}

fn read_snapshot(card: Option<&PathBuf>, world: Option<&str>, snapshot: Option<&PathBuf>) -> Vec<u8> {
    if let Some(path) = snapshot {
        return std::fs::read(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    }
    let Some(path) = card else {
        fail("need --card or --snapshot");
    };
    let image = std::fs::read(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    let ram = RamCard::from_image(&image).unwrap_or_else(|e| fail(&format!("{}: {e:?}", path.display())));
    let mut card = Card::new(ram);
    let mut list = [psx_mc::Entry {
        name: [0; psx_mc::MAX_NAME_LEN + 1],
        name_len: 0,
        blocks: 0,
    }; psx_mc::DATA_BLOCKS];
    let n = card.list(&mut list).unwrap_or_else(|e| fail(&format!("list: {e:?}")));
    let mut target: Option<String> = world.map(str::to_string);
    if target.is_none() {
        for e in &list[..n] {
            let name = e.name();
            if name.len() == 20 && name.starts_with("BESLES-00000VOXIDE") {
                target = Some(name.to_string());
                break;
            }
        }
    }
    let Some(name) = target else {
        fail("no VoXide world file on the card");
    };
    let mut buf = vec![0u8; MAX_DEMO_BYTES];
    let len = card
        .read(&name, &mut buf)
        .unwrap_or_else(|e| fail(&format!("{name}: {e:?}")));
    buf.truncate(len);
    buf
}

fn read_tape(path: &PathBuf) -> Vec<[u8; 6]> {
    let data = std::fs::read(path).unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    let (header, count, start_poll) = if data.len() >= 16 && &data[..8] == b"PXITAPE2" {
        (
            16usize,
            u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize,
            u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize,
        )
    } else if data.len() >= 12 && &data[..8] == b"PXITAPE1" {
        (12usize, u32::from_le_bytes(data[8..12].try_into().unwrap()) as usize, 0)
    } else {
        fail("tape is neither PXITAPE1 nor PXITAPE2");
    };
    let body = &data[header..];
    if body.len() < count * 6 {
        fail("tape is shorter than its sample count");
    }
    // A PXITAPE2 record begins at completed port-1 poll `start_poll`; hold the
    // neutral pad for the frames before it so scripted timing stays aligned.
    let mut samples = Vec::with_capacity(start_poll.saturating_add(count));
    for _ in 0..start_poll {
        samples.push([0, 0, 128, 128, 128, 128]);
    }
    samples.extend(
        body[..count * 6]
            .chunks_exact(6)
            .map(|c| <[u8; 6]>::try_from(c).unwrap()),
    );
    samples
}

fn main() {
    let mut card: Option<PathBuf> = None;
    let mut snapshot: Option<PathBuf> = None;
    let mut tape: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut card_out: Option<PathBuf> = None;
    let mut world: Option<String> = None;
    let mut slot: u8 = 0;
    let mut sim_n: u32 = 1;
    let mut cheat_flags: u16 = 0;
    let mut layout: u8 = 0;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let val = |args: &mut std::iter::Skip<std::env::Args>, name: &str| {
            args.next().unwrap_or_else(|| fail(&format!("{name} needs a value")))
        };
        match arg.as_str() {
            "--card" => card = Some(PathBuf::from(val(&mut args, "--card"))),
            "--snapshot" => snapshot = Some(PathBuf::from(val(&mut args, "--snapshot"))),
            "--tape" => tape = Some(PathBuf::from(val(&mut args, "--tape"))),
            "--out" => out = Some(PathBuf::from(val(&mut args, "--out"))),
            "--card-out" => card_out = Some(PathBuf::from(val(&mut args, "--card-out"))),
            "--world" => world = Some(val(&mut args, "--world")),
            "--god" => cheat_flags |= FLAG_CHEAT_GOD,
            "--hide-hud" => cheat_flags |= FLAG_CHEAT_HUD,
            "--fly" => cheat_flags |= FLAG_CHEAT_FLY,
            "--slot" => {
                slot = val(&mut args, "--slot").parse().unwrap_or_else(|_| fail("bad --slot"))
            }
            "--sim-n" => {
                sim_n = val(&mut args, "--sim-n")
                    .parse()
                    .unwrap_or_else(|_| fail("bad --sim-n"))
            }
            "--layout" => {
                layout = val(&mut args, "--layout")
                    .parse()
                    .unwrap_or_else(|_| fail("bad --layout"))
            }
            "-h" | "--help" => {
                println!("Usage: make-demo (--card CARD [--world NAME] | --snapshot FILE) --tape TAPE --out FILE [--slot N] [--sim-n N] [--layout N] [--god] [--hide-hud] [--fly]");
                return;
            }
            other => fail(&format!("unknown argument {other}")),
        }
    }
    if slot as usize >= MAX_SLOTS {
        fail("slot out of range");
    }
    if layout >= demo::MAX_LAYOUT_ID {
        fail("layout out of range");
    }
    let tape = tape.unwrap_or_else(|| fail("--tape is required"));
    let out = out.unwrap_or_else(|| fail("--out is required"));
    let snapshot = read_snapshot(card.as_ref(), world.as_deref(), snapshot.as_ref());
    if snapshot.len() < OFF_NAME + 8 || &snapshot[..4] != b"VOXS" {
        fail("snapshot is not a VOXS payload");
    }
    if let Err(e) = voxide_tools::save::validate_payload(&snapshot) {
        fail(&format!("snapshot is not a valid packed VOXS payload: {e}"));
    }
    let samples = read_tape(&tape);
    let mut events = vec![0u8; samples.len() * 16 + 16];
    let mut enc = Encoder::new();
    let mut sim_enc = SimEncoder::new();
    let mut sim_stream: Vec<u8> = Vec::new();
    let mut sim_ticks = 0u32;
    let mut run_buf = [0u8; 6];
    for s in &samples {
        let buttons = u16::from_le_bytes([s[0], s[1]]);
        let st = FrameState::from_raw_sticks(
            buttons,
            s[4] as i16 - 128,
            s[5] as i16 - 128,
            s[2] as i16 - 128,
            s[3] as i16 - 128,
            18,
            12,
            sim_n,
        );
        if !enc.push(&mut events, st) {
            fail("input stream buffer overflow");
        }
        if let Some((value, run)) = sim_enc.push(st.sim_n) {
            let n = encode_sim_run(value, run, &mut run_buf);
            sim_stream.extend_from_slice(&run_buf[..n]);
        }
        sim_ticks = sim_ticks.wrapping_add(sim_n);
    }
    if let Some((value, run)) = sim_enc.finish() {
        let n = encode_sim_run(value, run, &mut run_buf);
        sim_stream.extend_from_slice(&run_buf[..n]);
    }
    events.truncate(enc.len);
    if events.len() > u16::MAX as usize || sim_stream.len() > u16::MAX as usize {
        fail("input stream too large for the v2 header");
    }
    let total = HEADER_LEN + events.len() + sim_stream.len() + snapshot.len();
    if total > MAX_DEMO_BYTES {
        fail(&format!(
            "demo is {total} bytes; PS1 playback BUF holds {MAX_DEMO_BYTES}"
        ));
    }
    let mut file = vec![0u8; total];
    let mut name = [b' '; 8];
    name.copy_from_slice(&snapshot[OFF_NAME..OFF_NAME + 8]);
    // Keep the display name printable; the snapshot's raw bytes may contain 0.
    for b in &mut name {
        if !(0x20..=0x7E).contains(b) {
            *b = b' ';
        }
    }
    let h = Header {
        flags: cheat_flags,
        frame_count: samples.len() as u32,
        sim_ticks,
        input_len: events.len() as u16,
        sim_len: sim_stream.len() as u16,
        audio_len: 0,
        snapshot_len: snapshot.len() as u32,
        checksum: 0,
        world_name: name,
        slot,
        look_speed_x: 100,
        look_speed_y: 100,
        profile_flags: 0,
        layout,
    };
    let mut hdr = [0u8; HEADER_LEN];
    write_header(&mut hdr, &h);
    file[..HEADER_LEN].copy_from_slice(&hdr);
    let mut at = HEADER_LEN;
    file[at..at + events.len()].copy_from_slice(&events);
    at += events.len();
    file[at..at + sim_stream.len()].copy_from_slice(&sim_stream);
    at += sim_stream.len();
    file[at..at + snapshot.len()].copy_from_slice(&snapshot);
    if !seal(&mut file, total) {
        fail("could not seal demo header");
    }
    if demo::parse_file(&file).is_none() {
        fail("generated demo failed validation");
    }
    std::fs::write(&out, &file).unwrap_or_else(|e| fail(&format!("{}: {e}", out.display())));
    if let Some(path) = card_out {
        let mut card = Card::new(RamCard::new());
        card.format().unwrap_or_else(|e| fail(&format!("card format: {e:?}")));
        let name = format!("BESLES-00000VXDEMO{:02}", slot as usize + 1);
        card.write(&name, "VOXIDE DEMO", &file)
            .unwrap_or_else(|e| fail(&format!("card write: {e:?}")));
        card.validate_filesystem()
            .unwrap_or_else(|e| fail(&format!("card validate: {e:?}")));
        std::fs::write(&path, card.into_inner().image())
            .unwrap_or_else(|e| fail(&format!("{}: {e}", path.display())));
    }
    println!(
        "{}: {} frames, {} event + {} sim bytes, {} snapshot bytes, {} bytes, {} card blocks",
        out.display(),
        samples.len(),
        events.len(),
        sim_stream.len(),
        snapshot.len(),
        total,
        blocks_for_len(total)
    );
}
