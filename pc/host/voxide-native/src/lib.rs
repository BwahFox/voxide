//! Native VoXide Deluxe runner: initialises the host platform and runs the
//! actual PS1 game source (`voxide-game`) unchanged.

use std::path::PathBuf;
use voxide_host::Config;

pub fn usage(prog: &str) {
    eprintln!(
        "{prog} - native port of the PS1 game

USAGE:
  {prog} [--card PATH] [--skip-intro] [--scale N|auto] [--res N] [--texture-filter]
        [--geometry-correction|--no-geometry-correction] [--fullscreen|--windowed] [play]
  {prog} --card PATH --shot out.ppm --frames N [--new-world] [--seed N] [--flat] [--sky]
        [--load-slot N] [--demo N] [--speed N] [--script FILE] [--headless]
  --res N (1..4) selects internal rendering resolution (default 2, 640x480).
  Geometry correction (subpixel vertices + perspective-correct affine-texture
  fix) is on by default; use --no-geometry-correction for the faithful PS1 path.
  --texture-filter enables bilinear enhanced texture sampling.
  --widescreen enables true 16:9 wide FOV (426x240) with centred UI;
  --no-mouse-flick uses stick look.
  --fps N caps render rate while simulation stays fixed at 60 Hz
  (60 = PS1 speed; 90..480, or 0/unlimited).
  F2 in-game opens the PC settings menu (video, controls, key bindings).
  --agent-listen 127.0.0.1:PORT starts the structured JSON-lines agent server.
  Card/save subcommands are handled by the voxide-pc binary.
"
    );
}

fn parse_res(s: &str) -> Option<u8> {
    s.trim().parse::<u8>().ok().map(|v| v.clamp(1, 4))
}

fn parse_scale(s: &str) -> Option<u8> {
    let t = s.trim().to_ascii_lowercase();
    if t == "auto" || t == "0" {
        return Some(0);
    }
    t.parse::<u8>().ok().map(|v| v.clamp(1, 16))
}

/// Parse and run the game with command-line arguments (without argv[0]).
pub fn run_cli(args: &[String], prog: &str) {
    let mut cfg = Config::default();
    voxide_host::load_saved_settings(&mut cfg);
    let mut headless_flag = false;
    let mut auto_new = false;
    let mut auto_seed: Option<i32> = None;
    let mut auto_flat = false;
    let mut auto_sky = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--card" => {
                i += 1;
                if i < args.len() {
                    cfg.card_path = PathBuf::from(&args[i]);
                }
            }
            a if a.starts_with("--card=") => cfg.card_path = PathBuf::from(&a[7..]),
            "--shot" => {
                i += 1;
                if i < args.len() {
                    cfg.shot = Some(PathBuf::from(&args[i]));
                }
                cfg.headless = true;
            }
            a if a.starts_with("--shot=") => {
                cfg.shot = Some(PathBuf::from(&a[7..]));
                cfg.headless = true;
            }
            "--frames" => {
                i += 1;
                if i < args.len() {
                    cfg.frames = args[i].parse().unwrap_or(2);
                }
            }
            a if a.starts_with("--frames=") => {
                cfg.frames = a[9..].parse().unwrap_or(2);
            }
            "--headless" => headless_flag = true,
            "--skip-intro" => cfg.skip_intro = true,
            "--new-world" => auto_new = true,
            "--flat" => auto_flat = true,
            "--sky" => auto_sky = true,
            "--seed" => {
                i += 1;
                if i < args.len() {
                    auto_seed = args[i].parse().ok();
                }
            }
            a if a.starts_with("--seed=") => {
                auto_seed = a[7..].parse().ok();
            }
            "--load-slot" => {
                i += 1;
                if i < args.len() {
                    cfg.load_slot = args[i].parse::<u8>().ok().map(|v| v.saturating_sub(1));
                }
            }
            a if a.starts_with("--load-slot=") => {
                cfg.load_slot = a[12..].parse::<u8>().ok().map(|v| v.saturating_sub(1));
            }
            "--demo" => {
                i += 1;
                if i < args.len() {
                    cfg.demo_cd = args[i].parse::<usize>().ok().map(|v| v.saturating_sub(1));
                }
            }
            a if a.starts_with("--demo=") => {
                cfg.demo_cd = a[7..].parse::<usize>().ok().map(|v| v.saturating_sub(1));
            }
            "--mouse-sensitivity" => {
                i += 1;
                if i < args.len() {
                    cfg.mouse_sensitivity = args[i]
                        .parse::<f64>()
                        .ok()
                        .map(|v| (v / 100.0).clamp(0.1, 5.0))
                        .unwrap_or(1.0);
                }
            }
            a if a.starts_with("--mouse-sensitivity=") => {
                cfg.mouse_sensitivity = a[20..]
                    .parse::<f64>()
                    .ok()
                    .map(|v| (v / 100.0).clamp(0.1, 5.0))
                    .unwrap_or(1.0);
            }
            "--speed" => {
                i += 1;
                if i < args.len() {
                    cfg.speed = args[i].parse().unwrap_or(1.0);
                }
            }
            a if a.starts_with("--speed=") => {
                cfg.speed = a[8..].parse().unwrap_or(1.0);
            }
            "--scale" => {
                i += 1;
                if i < args.len() {
                    cfg.scale = parse_scale(&args[i]);
                }
            }
            a if a.starts_with("--scale=") => cfg.scale = parse_scale(&a[8..]),
            "--res" | "--resolution" | "--render-scale" => {
                i += 1;
                if i < args.len() {
                    if let Some(v) = parse_res(&args[i]) {
                        cfg.res_scale = v;
                    }
                }
            }
            a if a.starts_with("--res=") => {
                if let Some(v) = parse_res(&a[6..]) {
                    cfg.res_scale = v;
                }
            }
            a if a.starts_with("--resolution=") => {
                if let Some(v) = parse_res(&a[13..]) {
                    cfg.res_scale = v;
                }
            }
            a if a.starts_with("--render-scale=") => {
                if let Some(v) = parse_res(&a[15..]) {
                    cfg.res_scale = v;
                }
            }
            "--geometry-correction" => cfg.geometry_correction = true,
            "--no-geometry-correction" => cfg.geometry_correction = false,
            "--no-mouse-ui" => cfg.mouse_ui = false,
            "--mouse-ui" => cfg.mouse_ui = true,
            "--texture-filter" => cfg.texture_filter = true,
            "--no-texture-filter" => cfg.texture_filter = false,
            "--native-res" => {
                cfg.res_scale = 1;
                cfg.geometry_correction = false;
                cfg.texture_filter = false;
            }
            "--fps" => {
                i += 1;
                if i < args.len() {
                    if let Ok(v) = args[i].parse::<u16>() {
                        cfg.fps_limit = if v == 0 { 0 } else { v.clamp(30, 480) };
                    }
                }
            }
            a if a.starts_with("--fps=") => {
                if let Ok(v) = a[6..].parse::<u16>() {
                    cfg.fps_limit = if v == 0 { 0 } else { v.clamp(30, 480) };
                }
            }
            "--widescreen" => cfg.widescreen = true,
            "--no-widescreen" => cfg.widescreen = false,
            "--no-mouse-flick" => cfg.mouse_look_direct = false,
            "--fullscreen" => cfg.fullscreen = true,
            "--windowed" => cfg.fullscreen = false,
            "--assets" => {
                i += 1;
                if i < args.len() {
                    cfg.assets_dir = Some(PathBuf::from(&args[i]));
                }
            }
            a if a.starts_with("--assets=") => cfg.assets_dir = Some(PathBuf::from(&a[9..])),
            "--script" => {
                i += 1;
                if i < args.len() {
                    cfg.input_script = Some(PathBuf::from(&args[i]));
                }
            }
            a if a.starts_with("--script=") => cfg.input_script = Some(PathBuf::from(&a[9..])),
            "--agent-listen" => {
                i += 1;
                if i < args.len() {
                    cfg.agent_listen = Some(args[i].clone());
                }
            }
            a if a.starts_with("--agent-listen=") => {
                cfg.agent_listen = Some(a[15..].to_string());
            }
            "--exit-after-frames" => cfg.exit_after_frames = true,
            "--play" => {}
            "help" | "--help" | "-h" => {
                usage(prog);
                return;
            }
            "--version" | "-V" => {
                println!("voxide-native {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            other => {
                eprintln!("{prog}: unknown argument {other}");
                usage(prog);
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if auto_new {
        cfg.new_world = Some((auto_seed.unwrap_or(0), auto_flat, auto_sky));
    }
    if headless_flag || cfg.shot.is_some() {
        cfg.headless = true;
        std::env::set_var("SDL_VIDEODRIVER", "dummy");
        std::env::set_var("SDL_AUDIODRIVER", "dummy");
    }
    if cfg.shot.is_some() || (headless_flag && cfg.agent_listen.is_none()) {
        cfg.exit_after_frames = true;
    }
    if cfg.agent_listen.is_some() && cfg.shot.is_none() {
        cfg.exit_after_frames = false;
        cfg.frames = u32::MAX;
    }
    voxide_host::init(cfg);
    voxide_game::main();
}
