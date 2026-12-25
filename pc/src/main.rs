//! voxide-pc: native PC port of VoXide Deluxe.
//!
//! The game itself is the real PS1 game source (`game/src`), compiled for the
//! host by `voxide-game` and run through the native platform layer. This
//! binary adds card/save command-line utilities for the PS1 memory-card image.

use voxide_pc::card::{self, CardFile};
use voxide_pc::save;

fn usage() {
    eprintln!(
        "voxide-pc {} - native PC port of VoXide Deluxe

USAGE:
  voxide-pc [--card PATH] [--skip-intro] [--scale N|auto] [--res N] [--texture-filter]
            [--geometry-correction|--no-geometry-correction] [--widescreen]
            [--fps N] [--fullscreen|--windowed] [play]
  voxide-pc --card PATH --shot out.ppm --frames N [--new-world] [--seed N] [--flat] [--sky]
            [--load-slot N] [--demo N] [--speed N] [--script FILE] [--headless]
  voxide-pc --headless --skip-intro --new-world --agent-listen 127.0.0.1:7777
  In-game: press F2 for the PC settings menu (video/controls/keys).
  voxide-pc card new PATH                 create a formatted 128 KiB PS1 card
  voxide-pc card list PATH                list files on a PS1 card image
  voxide-pc card extract PATH NAME OUT    extract a file payload from a card
  voxide-pc card import PATH NAME FILE    write a file payload into a card
  voxide-pc save inspect FILE             inspect a .voxs/.mcd save
  voxide-pc save extract-card CARD SLOT OUT   extract world slot (1..99) payload
  voxide-pc save import-card CARD SLOT FILE   write a world payload into a card
  voxide-pc save info                     print save format details

Default card: $VOXIDE_CARD, else ~/.local/share/voxide-pc/memorycard.mcd
",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(cmd) = args.first() {
        match cmd.as_str() {
            "card" => {
                cmd_card(&args[1..]);
                return;
            }
            "save" => {
                cmd_save(&args[1..]);
                return;
            }
            "help" | "--help" | "-h" => {
                usage();
                return;
            }
            "--version" | "-V" => {
                println!("voxide-pc {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            _ => {}
        }
    }
    voxide_native::run_cli(&args, "voxide-pc");
}

fn cmd_card(args: &[String]) {
    if args.is_empty() {
        usage();
        return;
    }
    match args[0].as_str() {
        "new" => {
            let Some(path) = args.get(1) else {
                usage();
                return;
            };
            match card::create_blank_card(std::path::Path::new(path)) {
                Ok(()) => println!("created formatted memory card: {} (131072 bytes)", path),
                Err(e) => {
                    eprintln!("voxide-pc: {e}");
                    std::process::exit(1);
                }
            }
        }
        "list" => {
            let Some(path) = args.get(1) else {
                usage();
                return;
            };
            match CardFile::open(path) {
                Ok(mut c) => match c.is_formatted() {
                    Ok(true) => match c.list() {
                        Ok(list) => {
                            println!("formatted PS1 memory card: {} ({} of 15 blocks free)", path, c.free_blocks().unwrap_or(0));
                            for e in list {
                                println!("  {:24} {:>2} block(s)", e.name(), e.blocks);
                            }
                        }
                        Err(e) => {
                            eprintln!("voxide-pc: directory error: {e:?}");
                            std::process::exit(1);
                        }
                    },
                    Ok(false) => println!("{}: blank/unformatted card", path),
                    Err(e) => {
                        eprintln!("voxide-pc: {e:?}");
                        std::process::exit(1);
                    }
                },
                Err(e) => {
                    eprintln!("voxide-pc: {e}");
                    std::process::exit(1);
                }
            }
        }
        "extract" => {
            if args.len() < 4 {
                usage();
                return;
            }
            let (path, name, out) = (&args[1], &args[2], &args[3]);
            let mut c = CardFile::open(path).unwrap_or_else(|e| fail(&e.to_string()));
            match c.read(name) {
                Ok(data) => {
                    if let Err(e) = std::fs::write(out, &data) {
                        fail(&e.to_string());
                    }
                    println!("extracted {} ({} bytes) -> {}", name, data.len(), out);
                }
                Err(e) => fail(&format!("{e:?}")),
            }
        }
        "import" => {
            if args.len() < 4 {
                usage();
                return;
            }
            let (path, name, file) = (&args[1], &args[2], &args[3]);
            let data = std::fs::read(file).unwrap_or_else(|e| fail(&e.to_string()));
            let mut c = CardFile::open(path).unwrap_or_else(|e| fail(&e.to_string()));
            if !c.is_formatted().unwrap_or(false) {
                c.format().unwrap_or_else(|e| fail(&format!("{e:?}")));
            }
            c.write(name, "VoXide", &data).unwrap_or_else(|e| fail(&format!("{e:?}")));
            c.save().unwrap_or_else(|e| fail(&e.to_string()));
            println!("imported {} ({} bytes) as {}", file, data.len(), name);
        }
        _ => usage(),
    }
}

fn fail(msg: &str) -> ! {
    eprintln!("voxide-pc: {msg}");
    std::process::exit(1);
}

fn cmd_save(args: &[String]) {
    if args.is_empty() {
        usage();
        return;
    }
    match args[0].as_str() {
        "info" => {
            println!("VoXide save format: VOXS version {} (game/src/save.rs)", save::VERSION);
            println!("Card files: BESLES-00000VOXIDE01..99, title '{}'", save::FILE_TITLE);
            println!("Settings file: {}, title '{}'", save::SETTINGS_FILE, save::SETTINGS_TITLE);
            println!("Memory-card image: 131072 bytes (128 KiB), standard PS1 filesystem + PMC1 container");
            println!("Rolling window: reads VOXS v24..=v26 (older saves use docs/SAVE-CONVERSION.md); new saves write v26.");
            println!("PS1 memory-card file layout is implemented by psx-mc (same crate as the PS1 build).");
        }
        "inspect" => {
            let Some(file) = args.get(1) else {
                usage();
                return;
            };
            match save::load_payload_file(std::path::Path::new(file)) {
                Ok(ws) => {
                    let p = &ws.player;
                    println!("world name: {}", save::clean_name_str(&ws.name));
                    println!("payload version: {}", save::VERSION);
                    println!("dimension: {}  seed: {}  dragon_slain: {}", ws.dim, ws.seed, ws.dragon_slain);
                    println!("player: x={} y={} z={} yaw={} health={} food={} xp={} sel={}",
                        p.x, p.y, p.z, p.yaw, p.health, p.food, p.xp, p.selected);
                    let (tc, tt) = p.held_tool();
                    println!("held tool: class={} tier={} slot={}", tc, tt, p.stock.selected);
                    println!("hotbar:");
                    for (i, st) in p.stock.slots[..voxide_pc::inventory::HOTBAR_SLOTS].iter().enumerate() {
                        if !st.is_empty() {
                            println!("  {}: item={} count={} dur={}{}",
                                i, st.item, st.count, st.durability,
                                if i == p.stock.selected as usize { " *" } else { "" });
                        }
                    }
                    println!("armor: {:?}", p.stock.armor.iter().map(|s| (s.item, s.durability)).collect::<Vec<_>>());
                    println!("offhand: item={} count={} dur={}", p.stock.offhand.item, p.stock.offhand.count, p.stock.offhand.durability);
                    println!("day: {}  respawn: ({}, {})  mode flags: {} (creative={} flat={} peaceful={} sky={} time_lock={})",
                        ws.day, ws.respawn_bx, ws.respawn_bz, ws.flags,
                        ws.flags & 1 != 0, ws.flags & 2 != 0, ws.flags & 4 != 0,
                        ws.flags & 8 != 0, ws.flags & 16 != 0);
                    println!("weather: flags={} rain={} thunder={} clear={}",
                        ws.weather_flags, ws.rain_t, ws.thunder_t, ws.clear_t);
                    println!("wolves: {}", ws.n_wolves);
                    println!("chests: {}  furnaces: {}  edits: {}  save_seq: {}",
                        ws.chests.len(), ws.furnaces.len(), ws.edits.len(), ws.save_seq);
                    for i in 0..24 {
                        let mut found = None;
                        for slot in 0..16u8 {
                            if ws.signs.get(slot).is_some() {
                                if found.is_none() {
                                    found = Some(slot);
                                }
                            }
                        }
                        let _ = (i, found);
                        break;
                    }
                }
                Err(e) => fail(&e),
            }
        }
        "extract-card" => {
            if args.len() < 4 {
                usage();
                return;
            }
            let (card_path, slot_s, out) = (&args[1], &args[2], &args[3]);
            let slot: u8 = slot_s.parse::<u8>().map(|n| n.saturating_sub(1)).unwrap_or(0);
            let mut c = CardFile::open(card_path).unwrap_or_else(|e| fail(&e.to_string()));
            let name_b = save::world_name(slot);
            let name = std::str::from_utf8(&name_b).unwrap();
            match c.read(name) {
                Ok(data) => {
                    if let Err(e) = std::fs::write(out, &data) {
                        fail(&e.to_string());
                    }
                    println!("extracted {} ({} bytes) -> {}", name, data.len(), out);
                }
                Err(e) => fail(&format!("{e:?}")),
            }
        }
        "import-card" => {
            if args.len() < 4 {
                usage();
                return;
            }
            let (card_path, slot_s, file) = (&args[1], &args[2], &args[3]);
            let slot: u8 = slot_s.parse::<u8>().map(|n| n.saturating_sub(1)).unwrap_or(0);
            let data = std::fs::read(file).unwrap_or_else(|e| fail(&e.to_string()));
            if save::deserialize(&data).is_none() {
                fail("file is not a readable VoXide world payload");
            }
            let mut c = CardFile::open(card_path).unwrap_or_else(|e| fail(&e.to_string()));
            if !c.is_formatted().unwrap_or(false) {
                c.format().unwrap_or_else(|e| fail(&format!("{e:?}")));
            }
            let name_b = save::world_name(slot);
            let name = std::str::from_utf8(&name_b).unwrap();
            c.write(name, save::FILE_TITLE, &data)
                .unwrap_or_else(|e| fail(&format!("{e:?}")));
            c.save().unwrap_or_else(|e| fail(&e.to_string()));
            println!("wrote {} ({} bytes) as {}", file, data.len(), name);
        }
        _ => usage(),
    }
}
