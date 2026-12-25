//! voxide-pc: native PC port of VoXide Deluxe.
//!
//! Run with no arguments to play; `--card PATH` selects the PS1 memory-card
//! image (`.mcd`/`.mcr`, 128 KiB) to read and write. Subcommands manage cards
//! and inspect saves without opening a window.

use std::path::PathBuf;
use std::time::Instant;
use voxide_pc::card::{self, CardFile};
use voxide_pc::game::Game;
use voxide_pc::render::{Fb, TileCache};
use voxide_pc::save;
use voxide_pc::sdl::{Event, Sdl};

fn usage() {
    eprintln!(
        "voxide-pc {} - native PC port of VoXide Deluxe

USAGE:
  voxide-pc [--card PATH] [--skip-intro] [--scale N|auto] [--fullscreen|--windowed] [play]
  voxide-pc --card PATH --shot out.ppm --frames N [--new-world] [--seed N] [--load-slot N] [--demo N]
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
    // Dispatch subcommands first.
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
    let mut card_path = card::default_card_path();
    let mut shot: Option<PathBuf> = None;
    let mut frames: u32 = 2;
    let mut auto_new = false;
    let mut auto_seed: i32 = 0;
    let mut auto_load: Option<u8> = None;
    let mut auto_demo: Option<usize> = None;
    let mut auto_flat = false;
    let mut auto_sky = false;
    let mut headless = false;
    let mut skip_intro = false;
    let mut cli_scale: Option<u8> = None;
    let mut cli_fullscreen: Option<bool> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--card" => {
                i += 1;
                if i < args.len() {
                    card_path = PathBuf::from(&args[i]);
                }
            }
            a if a.starts_with("--card=") => card_path = PathBuf::from(&a[7..]),
            "--shot" => {
                i += 1;
                if i < args.len() {
                    shot = Some(PathBuf::from(&args[i]));
                }
                headless = true;
            }
            "--frames" => {
                i += 1;
                if i < args.len() {
                    frames = args[i].parse().unwrap_or(2);
                }
            }
            "--new-world" => auto_new = true,
            "--flat" => auto_flat = true,
            "--sky" => auto_sky = true,
            "--seed" => {
                i += 1;
                if i < args.len() {
                    auto_seed = args[i].parse().unwrap_or(0);
                }
            }
            "--load-slot" => {
                i += 1;
                if i < args.len() {
                    auto_load = args[i].parse().ok().map(|v: u8| v.saturating_sub(1));
                }
            }
            "--demo" => {
                i += 1;
                if i < args.len() {
                    auto_demo = args[i].parse::<usize>().ok().map(|v| v.saturating_sub(1));
                }
            }
            "--skip-intro" => skip_intro = true,
            "--scale" => {
                i += 1;
                if i < args.len() {
                    cli_scale = Some(parse_display_scale(&args[i]).unwrap_or(0));
                }
            }
            a if a.starts_with("--scale=") => {
                cli_scale = Some(parse_display_scale(&a[8..]).unwrap_or(0));
            }
            "--fullscreen" => cli_fullscreen = Some(true),
            "--windowed" => cli_fullscreen = Some(false),
            "--play" => {}
            other => {
                eprintln!("voxide-pc: unknown argument {other}");
                usage();
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if headless {
        std::env::set_var("SDL_VIDEODRIVER", "dummy");
        std::env::set_var("SDL_AUDIODRIVER", "dummy");
    }
    if let Err(e) = run_game(card_path, shot, frames, auto_new, auto_seed, auto_load, auto_demo, auto_flat, auto_sky, headless, skip_intro, cli_scale, cli_fullscreen) {
        eprintln!("voxide-pc: {e}");
        std::process::exit(1);
    }
}

fn run_game(
    card_path: PathBuf,
    shot: Option<PathBuf>,
    frames: u32,
    auto_new: bool,
    auto_seed: i32,
    auto_load: Option<u8>,
    auto_demo: Option<usize>,
    auto_flat: bool,
    auto_sky: bool,
    headless: bool,
    skip_intro: bool,
    cli_scale: Option<u8>,
    cli_fullscreen: Option<bool>,
) -> Result<(), String> {
    let mut game = Game::new(card_path)?;
    let mut fb = Fb::new();
    let cache = TileCache::new();
    if auto_load.is_some() || auto_new {
        // Ensure we have a playable world for headless shots too.
        if auto_load.is_none() {
            game.new_world.seed_text = format!("{}", auto_seed);
            game.new_world.flat = auto_flat;
            game.new_world.sky = auto_sky;
            game.start_new_world();
        }
    }
    if let Some(slot) = auto_load {
        if let Err(e) = game.load_slot(slot) {
            return Err(format!("load slot {}: {e}", slot + 1));
        }
    }
    if let Some(idx) = auto_demo {
        game.start_demo(voxide_pc::demo_run::AttractDemo::Cd(idx), false)
            .map_err(|e| format!("demo {}: {e}", idx + 1))?;
    }
    game.apply_cli_display(cli_scale, cli_fullscreen);
    let start_scale = Sdl::scale_value(game.display_scale, fb.w, fb.h);
    let mut sdl = Sdl::new_scaled("VoXide Deluxe - PC Port", fb.w, fb.h, headless, start_scale)?;
    if !headless && game.display_fullscreen {
        sdl.set_fullscreen(true);
    }
    let mut applied_scale = game.display_scale;
    let mut applied_fullscreen = game.display_fullscreen;
    let mut mouse_captured = false;
    let mut text_on = false;
    let mut last = Instant::now();
    if !headless && !skip_intro {
        let vol = game.music.volume_pct();
        let mut intro = voxide_pc::intro::Intro::new(&mut game.audio, vol);
        loop {
            let events = sdl.poll_events();
            let pad = sdl.poll_pad();
            let mut quit = false;
            let mut skipped = intro.can_skip() && pad.any_pressed();
            for ev in &events {
                match ev {
                    Event::Quit => quit = true,
                    Event::Key { down: true, .. } | Event::MouseButton { down: true, .. }
                        if intro.can_skip() =>
                    {
                        skipped = true;
                    }
                    _ => {}
                }
            }
            if quit {
                game.quit = true;
                break;
            }
            let now = Instant::now();
            let dt = (now - last).as_secs_f32().min(0.1);
            last = now;
            if skipped || intro.update(dt, &mut game.audio) {
                break;
            }
            intro.draw(&mut fb);
            sdl.present(&fb.px);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        intro.finish(&mut game.audio);
        last = Instant::now();
        if game.quit {
            return Ok(());
        }
    }
    let mut frame_no = 0u32;

    while !game.quit && !game.exit_to_desktop {
        let events: Vec<Event> = sdl.poll_events();
        let pad = sdl.poll_pad();
        game.handle_events(&events);
        game.update_pad(pad);
        if game.display_scale != applied_scale || game.display_fullscreen != applied_fullscreen {
            applied_scale = game.display_scale;
            applied_fullscreen = game.display_fullscreen;
            if !headless {
                sdl.apply_display(applied_scale, applied_fullscreen);
            }
        }
        if game.quit || game.exit_to_desktop {
            break;
        }
        let want_mouse = game.wants_mouse_capture() && !headless;
        if want_mouse != mouse_captured {
            sdl.set_relative_mouse(want_mouse);
            mouse_captured = want_mouse;
        }
        let want_text = game.wants_text_input() && !headless;
        if want_text != text_on {
            if want_text {
                sdl.start_text_input();
            } else {
                sdl.stop_text_input();
            }
            text_on = want_text;
        }
        let now = Instant::now();
        let dt = if headless {
            1.0 / 60.0
        } else {
            (now - last).as_secs_f32().min(0.1)
        };
        last = now;
        game.advance(dt);
        game.draw(&mut fb, &cache);
        sdl.present(&fb.px);
        frame_no += 1;

        if let Some(path) = &shot {
            if frame_no >= frames.max(1) {
                write_ppm(path, fb.w, fb.h, &fb.px)?;
                println!(
                    "voxide-pc: wrote {} ({}x{}), screen={:?}, world={} tick={}",
                    path.display(),
                    fb.w,
                    fb.h,
                    game.screen,
                    game.has_world,
                    game.game_tick
                );
                break;
            }
        }
        if headless && shot.is_none() && frame_no >= frames.max(1) {
            break;
        }
        if !headless {
            if game.fps_cap_30() {
                // 30 FPS cap: sleep until the frame slot is over, keeping the
                // simulation's accumulator at two 60 Hz ticks per rendered frame.
                let target = std::time::Duration::from_micros(33_334);
                let elapsed = last.elapsed();
                if elapsed < target {
                    std::thread::sleep(target - elapsed);
                }
            } else {
                // PRESENTVSYNC usually paces the loop; a tiny sleep yields the
                // CPU to the compositor on software renderers.
                let frame_ms = last.elapsed().as_millis() as u64;
                if frame_ms < 8 {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
        }
    }
    Ok(())
}

fn parse_display_scale(s: &str) -> Option<u8> {
    let t = s.trim().to_ascii_lowercase();
    if t == "auto" || t == "0" {
        return Some(0);
    }
    t.parse::<u8>().ok().map(|v| v.clamp(1, 16))
}

fn write_ppm(path: &std::path::Path, w: usize, h: usize, px: &[u32]) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let mut f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    write!(f, "P6\n{} {}\n255\n", w, h).map_err(|e| e.to_string())?;
    let mut buf = Vec::with_capacity(w * h * 3);
    for &p in px {
        buf.push(((p >> 16) & 255) as u8);
        buf.push(((p >> 8) & 255) as u8);
        buf.push((p & 255) as u8);
    }
    f.write_all(&buf).map_err(|e| e.to_string())?;
    Ok(())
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
