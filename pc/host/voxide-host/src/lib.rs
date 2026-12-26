//! Host platform services for the native VoXide port: clock/VBlank cadence,
//! SDL window + input, headless screenshots, the memory-card image and the
//! virtual game disc built from the repo's cooked assets.
//!
//! Nothing in this crate knows about PS1 game rules. The host `psx-io` /
//! `psx-rt` shims translate PS1 hardware calls into these services.

#![allow(static_mut_refs)]

#[cfg(not(feature = "legacy-win98"))]
#[path = "../../../src/sdl.rs"]
pub mod sdl;
#[cfg(feature = "legacy-win98")]
#[path = "win98.rs"]
pub mod sdl;
mod agent;
mod gl_gpu;
mod pc_menu;
pub mod xa;

use std::collections::HashMap;

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub use sdl::{Event, PadRaw, Sdl};

pub const BUTTON_SELECT: u16 = 1 << 0;
pub const BUTTON_L3: u16 = 1 << 1;
pub const BUTTON_R3: u16 = 1 << 2;
pub const BUTTON_START: u16 = 1 << 3;
pub const BUTTON_UP: u16 = 1 << 4;
pub const BUTTON_RIGHT: u16 = 1 << 5;
pub const BUTTON_DOWN: u16 = 1 << 6;
pub const BUTTON_LEFT: u16 = 1 << 7;
pub const BUTTON_L2: u16 = 1 << 8;
pub const BUTTON_R2: u16 = 1 << 9;
pub const BUTTON_L1: u16 = 1 << 10;
pub const BUTTON_R1: u16 = 1 << 11;
pub const BUTTON_TRIANGLE: u16 = 1 << 12;
pub const BUTTON_CIRCLE: u16 = 1 << 13;
pub const BUTTON_CROSS: u16 = 1 << 14;
pub const BUTTON_SQUARE: u16 = 1 << 15;

/// PC-only remappable keyboard actions (F2 settings > CONTROLS/KEYS).
pub const KEY_ACTIONS: usize = 20;
pub const KEY_ACTION_NAMES: [&str; KEY_ACTIONS] = [
    "MOVE FORWARD",
    "MOVE BACK",
    "MOVE LEFT",
    "MOVE RIGHT",
    "LOOK UP",
    "LOOK DOWN",
    "LOOK LEFT",
    "LOOK RIGHT",
    "JUMP / CROSS",
    "SNEAK / CIRCLE",
    "USE / L2",
    "MINE / R2",
    "PREV ITEM / L1",
    "NEXT ITEM / R1",
    "INVENTORY",
    "CRAFTING",
    "PAUSE / START",
    "DROP / SELECT",
    "SPRINT / L3",
    "PICK / R3",
];

pub const K_FWD: usize = 0;
pub const K_BACK: usize = 1;
pub const K_LEFT: usize = 2;
pub const K_RIGHT: usize = 3;
pub const K_LOOK_UP: usize = 4;
pub const K_LOOK_DOWN: usize = 5;
pub const K_LOOK_LEFT: usize = 6;
pub const K_LOOK_RIGHT: usize = 7;
pub const K_CROSS: usize = 8;
pub const K_CIRCLE: usize = 9;
pub const K_L2: usize = 10;
pub const K_R2: usize = 11;
pub const K_L1: usize = 12;
pub const K_R1: usize = 13;
pub const K_TRIANGLE: usize = 14;
pub const K_SQUARE: usize = 15;
pub const K_START: usize = 16;
pub const K_SELECT: usize = 17;
pub const K_L3: usize = 18;
pub const K_R3: usize = 19;

pub const DEFAULT_BINDINGS: [i32; KEY_ACTIONS] = [
    sdl::SC_W,
    sdl::SC_S,
    sdl::SC_A,
    sdl::SC_D,
    sdl::SC_UP,
    sdl::SC_DOWN,
    sdl::SC_LEFT,
    sdl::SC_RIGHT,
    sdl::SC_SPACE,
    sdl::SC_LSHIFT,
    sdl::SC_E,
    sdl::SC_F,
    sdl::SC_Q,
    sdl::SC_R,
    sdl::SC_C,
    sdl::SC_V,
    sdl::SC_TAB,
    sdl::SC_DELETE,
    sdl::SC_Z,
    sdl::SC_X,
];

/// PC-exclusive renderer selection. `Pc` is the modern OpenGL renderer
/// (window-resolution framebuffer, perspective-correct textured triangles);
/// `Ps1` is the faithful PS1 software rasterizer (with the optional enhanced
/// resolution/geometry-correction paths).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Pc,
    Ps1,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub headless: bool,
    pub shot: Option<PathBuf>,
    /// Present frames before writing `shot` / exiting headless.
    pub frames: u32,
    pub exit_after_frames: bool,
    pub card_path: PathBuf,
    pub assets_dir: Option<PathBuf>,
    pub speed: f64,
    /// Mouse look sensitivity multiplier (1.0 = default).
    pub mouse_sensitivity: f64,
    /// PC-exclusive internal rendering resolution multiplier (1..=4).
    pub res_scale: u8,
    /// PGXP-style subpixel geometry + perspective-correct texturing.
    pub geometry_correction: bool,
    /// Bilinear texture filtering in the enhanced/PC renderer.
    pub texture_filter: bool,
    /// Which renderer to use (PC modern GPU vs PS1 software).
    pub render_mode: RenderMode,
    /// True widescreen: 426x240 framebuffer, wider FOV, centred 320x240 UI.
    pub widescreen: bool,
    /// Render frame-rate cap in Hz (`60` = PS1 speed; `0` = unlimited).
    pub fps_limit: u16,
    /// Host software mouse cursor and menu hover/click bridge.
    pub mouse_ui: bool,
    /// Direct (uncapped/flick) mouse look instead of the PS1 stick mapping.
    pub mouse_look_direct: bool,
    /// Remappable keyboard scancodes per action.
    pub bindings: [i32; KEY_ACTIONS],
    /// Optional TCP address (host:port) for the structured agent I/O server.
    pub agent_listen: Option<String>,
    pub scale: Option<u8>,
    /// Optional explicit window/framebuffer size (used at startup and for
    /// deterministic headless PC captures at a chosen aspect).
    pub window_size: Option<(u32, u32)>,
    pub fullscreen: bool,
    pub skip_intro: bool,
    pub input_script: Option<PathBuf>,
    /// Host startup shortcut: start a new world immediately (seed, flat, sky).
    pub new_world: Option<(i32, bool, bool)>,
    /// Host startup shortcut: load a card world slot (0-based) immediately.
    pub load_slot: Option<u8>,
    /// Host startup shortcut: play a CD demo index (0-based) immediately.
    pub demo_cd: Option<usize>,
    /// Legacy Windows 98 benchmark: measure this many frames after a 60-frame
    /// warmup, write a performance report and exit. Used by PERF.BAT.
    pub benchmark_frames: Option<u32>,
    pub benchmark_report: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            headless: false,
            shot: None,
            frames: u32::MAX,
            exit_after_frames: false,
            card_path: default_card_path(),
            assets_dir: None,
            speed: 1.0,
            mouse_sensitivity: 1.0,
            res_scale: if cfg!(feature = "legacy-win98") { 1 } else { 2 },
            geometry_correction: !cfg!(feature = "legacy-win98"),
            texture_filter: false,
            render_mode: if cfg!(feature = "legacy-win98") { RenderMode::Ps1 } else { RenderMode::Pc },
            widescreen: false,
            fps_limit: 60,
            mouse_ui: true,
            mouse_look_direct: true,
            bindings: DEFAULT_BINDINGS,
            agent_listen: None,
            scale: None,
            window_size: None,
            fullscreen: false,
            skip_intro: false,
            input_script: None,
            new_world: None,
            load_slot: None,
            demo_cd: None,
            benchmark_frames: None,
            benchmark_report: None,
        }
    }
}

pub fn default_card_path() -> PathBuf {
    if let Ok(p) = std::env::var("VOXIDE_CARD") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    #[cfg(feature = "legacy-win98")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join("memorycard.mcd");
            }
        }
        PathBuf::from("memorycard.mcd")
    }
    #[cfg(not(feature = "legacy-win98"))]
    {
        if let Ok(x) = std::env::var("XDG_DATA_HOME") {
            if !x.is_empty() {
                return PathBuf::from(x).join("voxide-pc").join("memorycard.mcd");
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("voxide-pc")
            .join("memorycard.mcd")
    }
}

/// Persistent PC-port settings file (F2 menu):
/// `$VOXIDE_CONFIG`, else `$XDG_CONFIG_HOME/voxide-pc/settings.conf`,
/// else `~/.config/voxide-pc/settings.conf`.
pub fn settings_path() -> PathBuf {
    if let Ok(p) = std::env::var("VOXIDE_CONFIG") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    #[cfg(feature = "legacy-win98")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                return dir.join("settings.conf");
            }
        }
        PathBuf::from("settings.conf")
    }
    #[cfg(not(feature = "legacy-win98"))]
    {
        if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
            if !x.is_empty() {
                return PathBuf::from(x).join("voxide-pc").join("settings.conf");
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home)
            .join(".config")
            .join("voxide-pc")
            .join("settings.conf")
    }
}

fn parse_bool_text(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" => Some(false),
        _ => None,
    }
}

/// Apply saved PC settings over the defaults before CLI parsing, so explicit
/// command-line flags still win.
pub fn load_saved_settings(cfg: &mut Config) {
    let Ok(text) = fs::read_to_string(settings_path()) else {
        return;
    };
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "res_scale" => {
                if let Ok(n) = v.parse::<u8>() {
                    cfg.res_scale = n.clamp(1, 4);
                }
            }
            "texture_filter" => {
                if let Some(b) = parse_bool_text(v) {
                    cfg.texture_filter = b;
                }
            }
            "renderer" => match v.to_ascii_lowercase().as_str() {
                "pc" | "gpu" | "gl" | "modern" => cfg.render_mode = RenderMode::Pc,
                "ps1" | "psx" | "software" | "native" => cfg.render_mode = RenderMode::Ps1,
                _ => {}
            },
            "geometry_correction" => {
                if let Some(b) = parse_bool_text(v) {
                    cfg.geometry_correction = b;
                }
            }
            "widescreen" => {
                if let Some(b) = parse_bool_text(v) {
                    cfg.widescreen = b;
                }
            }
            "fps_limit" => {
                if let Ok(n) = v.parse::<u16>() {
                    cfg.fps_limit = if n == 0 { 0 } else { n.clamp(30, 480) };
                }
            }
            "window_scale" => {
                if let Ok(n) = v.parse::<u8>() {
                    cfg.scale = if n == 0 { Some(0) } else { Some(n.clamp(1, 16)) };
                }
            }
            "fullscreen" => {
                if let Some(b) = parse_bool_text(v) {
                    cfg.fullscreen = b;
                }
            }
            "mouse_sensitivity" => {
                if let Ok(n) = v.parse::<f64>() {
                    cfg.mouse_sensitivity = (n / 100.0).clamp(0.1, 5.0);
                }
            }
            "mouse_ui" => {
                if let Some(b) = parse_bool_text(v) {
                    cfg.mouse_ui = b;
                }
            }
            "mouse_look_direct" => {
                if let Some(b) = parse_bool_text(v) {
                    cfg.mouse_look_direct = b;
                }
            }
            k if k.starts_with("key") => {
                if let Ok(idx) = k[3..].parse::<usize>() {
                    if idx < KEY_ACTIONS {
                        if let Ok(sc) = v.parse::<i32>() {
                            cfg.bindings[idx] = sc;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn save_settings(cfg: &Config) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let scale = cfg.scale.map(|s| s as i32).unwrap_or(3);
    let fps = cfg.fps_limit;
    let mut out = String::new();
    out.push_str("# VoXide Deluxe PC settings (F2 in-game)\n");
    out.push_str(&format!("res_scale={}\n", cfg.res_scale.clamp(1, 4)));
    out.push_str(&format!("texture_filter={}\n", cfg.texture_filter as u8));
    out.push_str(&format!(
        "renderer={}\n",
        match cfg.render_mode {
            RenderMode::Pc => "pc",
            RenderMode::Ps1 => "ps1",
        }
    ));
    out.push_str(&format!(
        "geometry_correction={}\n",
        cfg.geometry_correction as u8
    ));
    out.push_str(&format!("widescreen={}\n", cfg.widescreen as u8));
    out.push_str(&format!("fps_limit={}\n", fps));
    out.push_str(&format!("window_scale={}\n", scale));
    out.push_str(&format!("fullscreen={}\n", cfg.fullscreen as u8));
    out.push_str(&format!(
        "mouse_sensitivity={}\n",
        (cfg.mouse_sensitivity * 100.0).round().clamp(10.0, 500.0) as i32
    ));
    out.push_str(&format!("mouse_ui={}\n", cfg.mouse_ui as u8));
    out.push_str(&format!(
        "mouse_look_direct={}\n",
        cfg.mouse_look_direct as u8
    ));
    for (i, &sc) in cfg.bindings.iter().enumerate() {
        out.push_str(&format!("key{}={}\n", i, sc));
    }
    let tmp = path.with_extension("conf.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

pub fn save_settings_from_host() {
    if let Some(h) = unsafe { (*std::ptr::addr_of!(HOST)).as_ref() } {
        save_settings(&h.cfg);
    }
}

pub fn find_assets_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("VOXIDE_ASSETS") {
        let d = PathBuf::from(p);
        if d.is_dir() {
            return Some(d);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let mut cur: Option<&Path> = Some(cwd.as_path());
        while let Some(p) = cur {
            for cand in [p.join("assets"), p.join("..").join("assets")] {
                if cand.is_dir() {
                    return Some(cand);
                }
            }
            cur = p.parent();
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent();
        while let Some(p) = cur {
            let cand = p.join("assets");
            if cand.is_dir() {
                return Some(cand);
            }
            cur = p.parent();
        }
    }
    None
}

#[derive(Copy, Clone, Debug)]
pub struct PadInput {
    pub buttons: u16,
    pub lx: u8,
    pub ly: u8,
    pub rx: u8,
    pub ry: u8,
}

impl Default for PadInput {
    fn default() -> Self {
        Self {
            buttons: 0,
            lx: 0x80,
            ly: 0x80,
            rx: 0x80,
            ry: 0x80,
        }
    }
}

#[derive(Clone, Debug)]
struct TapePoint {
    frame: u32,
    buttons: u16,
    sticks: Option<[u8; 4]>,
}

/// Scripted absolute mouse sample for headless UI tests and agent scripts.
#[derive(Clone, Debug)]
struct MousePoint {
    frame: u32,
    x: i16,
    y: i16,
    /// bit 0 = left down, bit 1 = right down
    buttons: u8,
    wheel: i32,
}

#[allow(dead_code)]
#[derive(Clone)]
enum DiscSource {
    File(PathBuf),
    Memory(Vec<u8>),
    Zero,
}

struct DiscFile {
    name: String,
    lba: u32,
    size: u32,
    source: DiscSource,
}

struct Disc {
    files: Vec<DiscFile>,
    sectors: u32,
}

impl Disc {
    fn empty() -> Self {
        Self {
            files: Vec::new(),
            sectors: 0,
        }
    }

    fn add_file(&mut self, name: &str, source: DiscSource, size: u32, lba: Option<u32>) {
        let lba = lba.unwrap_or_else(|| self.sectors.max(2048));
        let sectors = (size.max(1) + 2047) / 2048;
        if lba.checked_add(sectors).is_some() {
            self.sectors = self.sectors.max(lba + sectors);
        }
        self.files.push(DiscFile {
            name: name.to_string(),
            lba,
            size,
            source,
        });
    }

    fn find(&self, name: &str) -> Option<(u32, u32)> {
        self.files
            .iter()
            .find(|f| f.name == name)
            .map(|f| (f.lba, f.size))
    }

    fn read_sector(&self, lba: u32, out: &mut [u8; 2048]) -> bool {
        out.fill(0);
        let Some(file) = self
            .files
            .iter()
            .find(|f| lba >= f.lba && lba < f.lba + (f.size.max(1) + 2047) / 2048)
        else {
            return false;
        };
        let off = (lba - file.lba) as usize * 2048;
        let remain = (file.size as usize).saturating_sub(off);
        if remain == 0 {
            return true;
        }
        let take = remain.min(2048);
        match &file.source {
            DiscSource::Zero => {}
            DiscSource::Memory(bytes) => {
                if off < bytes.len() {
                    let n = take.min(bytes.len() - off);
                    out[..n].copy_from_slice(&bytes[off..off + n]);
                }
            }
            DiscSource::File(path) => {
                if let Ok(mut f) = fs::File::open(path) {
                    if f.seek(SeekFrom::Start(off as u64)).is_ok() {
                        let mut tmp = vec![0u8; take];
                        if f.read_exact(&mut tmp).is_ok() {
                            out[..take].copy_from_slice(&tmp);
                        } else if let Ok(n) = f.read(&mut tmp) {
                            out[..n].copy_from_slice(&tmp[..n]);
                        }
                    }
                }
            }
        }
        true
    }
}

fn fnv1a32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

fn build_world_pack(assets: &Path) -> Option<Vec<u8>> {
    let dir = assets.join("sfx").join("pak");
    let payload = fs::read(dir.join("chunk_3000.bin")).ok()?;
    let payload_sectors = ((payload.len().max(1) + 2047) / 2048) as u32;
    let total_sectors = 1 + payload_sectors;
    let mut pack = vec![0u8; (1 + payload_sectors as usize) * 2048];
    pack[..8].copy_from_slice(b"PSOXWPAK");
    pack[8..12].copy_from_slice(&1u32.to_le_bytes());
    pack[12..16].copy_from_slice(&1u32.to_le_bytes());
    pack[16..20].copy_from_slice(&total_sectors.to_le_bytes());
    pack[20..24].copy_from_slice(&1u32.to_le_bytes());
    pack[24..28].copy_from_slice(&24u32.to_le_bytes());
    // Entry 0 at byte 28.
    pack[28..32].copy_from_slice(&3000u32.to_le_bytes());
    pack[32..36].copy_from_slice(&1u32.to_le_bytes());
    pack[36..40].copy_from_slice(&payload_sectors.to_le_bytes());
    pack[40..44].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    pack[44..48].copy_from_slice(&fnv1a32(&payload).to_le_bytes());
    pack[2048..2048 + payload.len()].copy_from_slice(&payload);
    Some(pack)
}

fn build_disc(assets: Option<&Path>) -> Disc {
    let mut disc = Disc::empty();
    let Some(assets) = assets else {
        return disc;
    };
    if let Some(pack) = build_world_pack(assets) {
        let size = pack.len() as u32;
        disc.add_file("WORLD.PAK", DiscSource::Memory(pack), size, Some(1024));
    }
    let add_asset = |disc: &mut Disc, name: &str, rel: &str| {
        let path = assets.join(rel);
        if let Ok(meta) = fs::metadata(&path) {
            if meta.is_file() {
                let size = meta.len().min(u32::MAX as u64) as u32;
                disc.add_file(name, DiscSource::File(path), size, None);
            }
        }
    };
    add_asset(&mut disc, "INTRO.XA", "intro/INTRO.XA");
    for n in 1..=3 {
        add_asset(
            &mut disc,
            &format!("MUSIC{}.XA", n),
            &format!("music/MUSIC{}.XA", n),
        );
    }
    for n in 0..=15 {
        add_asset(
            &mut disc,
            &format!("LAYOUT{}.DAT", n),
            &format!("layouts/LAYOUT{}.DAT", n),
        );
    }
    for n in 1..=8 {
        add_asset(
            &mut disc,
            &format!("DEMO{}.VXD", n),
            &format!("demos/DEMO{}.VXD", n),
        );
    }
    disc
}

struct CardState {
    path: PathBuf,
    data: Box<[u8; 131072]>,
    /// Set only when an incremental frame write could not reach the card
    /// file and the whole image still needs the fallback save.
    dirty: bool,
    /// Open handle for direct 128-byte frame writes. The game card is a flat
    /// 128 KiB image, so changing one frame is a seek + 128-byte write rather
    /// than rewriting/renaming the whole image on every card frame.
    file: Option<fs::File>,
}

impl CardState {
    fn open(path: PathBuf) -> Self {
        let mut data = Box::new([0u8; 131072]);
        if let Ok(bytes) = fs::read(&path) {
            if bytes.len() == data.len() {
                data.copy_from_slice(&bytes);
            }
        }
        let file = fs::metadata(&path)
            .ok()
            .filter(|m| m.len() == 131072)
            .and_then(|_| fs::OpenOptions::new().read(true).write(true).open(&path).ok());
        Self {
            path,
            data,
            dirty: false,
            file,
        }
    }

    fn ensure_file(&mut self) -> bool {
        if self.file.is_some() {
            return true;
        }
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let needs_init = fs::metadata(&self.path)
            .map(|m| m.len() != 131072)
            .unwrap_or(true);
        if !needs_init {
            if let Ok(f) = fs::OpenOptions::new().read(true).write(true).open(&self.path) {
                self.file = Some(f);
                return true;
            }
        }
        if let Ok(mut f) = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&self.path)
        {
            if f.write_all(self.data.as_slice()).is_ok() {
                self.file = Some(f);
                return true;
            }
        }
        false
    }

    fn write_frame(&mut self, frame: u16, bytes: &[u8; 128]) -> bool {
        if frame >= 1024 {
            return false;
        }
        let at = frame as usize * 128;
        self.data[at..at + 128].copy_from_slice(bytes);
        if self.ensure_file() {
            if let Some(f) = self.file.as_mut() {
                if f.seek(SeekFrom::Start(at as u64)).is_ok() && f.write_all(bytes).is_ok() {
                    self.dirty = false;
                    return true;
                }
            }
        }
        self.dirty = true;
        true
    }

    /// Fallback whole-image save (used only if incremental writes failed).
    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let tmp = self.path.with_extension("mcd.tmp");
        if fs::write(&tmp, self.data.as_slice()).is_ok() {
            let _ = fs::rename(&tmp, &self.path);
            self.dirty = false;
            self.file = None;
        }
    }
}

struct Host {
    cfg: Config,
    start: Instant,
    sdl: Option<Sdl>,
    /// Hidden GL window/context used for headless PC-renderer captures.
    hidden_sdl: Option<Sdl>,
    /// Modern PC GPU renderer (GL context lives in `sdl` / `hidden_sdl`).
    pc_gl: Option<crate::gl_gpu::PcGl>,
    last_display_y: u16,
    keys: [bool; 512],
    /// Keyboard text capture for the sign editor: when on, keyboard keys no
    /// longer map to the PS1 pad and printable text/backspace/enter/escape
    /// events queue for the game instead.
    text_mode: bool,
    text_queue: Vec<u8>,
    mouse_buttons: u8,
    mouse_dx: f64,
    mouse_dy: f64,
    ui_active: bool,
    ui_win_pos: Option<(f32, f32)>,
    ui_pos: Option<(f32, f32)>,
    ui_prev_pos: Option<(i16, i16)>,
    ui_moved: bool,
    ui_left_clicks: u32,
    ui_right_clicks: u32,
    ui_wheel: i32,
    ui_virtual_buttons: u8,
    ui_virtual_wheel_pending: i32,
    mouse_direct: bool,
    mouse_direct_game: bool,
    pc_menu: crate::pc_menu::PcMenu,
    last_frame: Vec<u32>,
    last_w: usize,
    last_h: usize,
    pause_offset: Duration,
    clock_offset: f64,
    render_pacing: bool,
    last_frame_at: Option<Instant>,
    menu_open_vblank: u32,
    menu_pause_start: Option<Instant>,
    menu_key_events: Vec<i32>,
    menu_left_clicks: u32,
    menu_right_clicks: u32,
    menu_wheel: i32,
    menu_win_pos: Option<(f32, f32)>,
    menu_mouse: Option<(f32, f32)>,
    agent: Option<agent::AgentServer>,
    agent_ready: bool,
    agent_clock: u32,
    agent_run_frames: u32,
    agent_pad: Option<PadInput>,
    agent_pad_frames: u32,
    agent_snapshot: voxide_agent::Snapshot,
    agent_snapshot_seq: u32,
    agent_names: Vec<String>,
    agent_mouse_pos: Option<(i16, i16)>,
    agent_mouse_buttons: u8,
    agent_mouse_clicks_left: u32,
    agent_mouse_clicks_right: u32,
    agent_mouse_wheel: i32,
    tape: Vec<TapePoint>,
    mouse_tape: Vec<MousePoint>,
    gamepad: PadRaw,
    pad: PadInput,
    present_count: u32,
    bench_last: Option<Instant>,
    bench_sum_ms: f64,
    bench_min_ms: f64,
    bench_max_ms: f64,
    bench_count: u32,
    shot_written: bool,
    disc: Disc,
    card: CardState,
    mixer: Option<sdl::Mixer>,
    xa_cache: HashMap<String, PathBuf>,
    sfx_written: HashMap<String, PathBuf>,
    audio_dir: PathBuf,
}

static mut HOST: Option<Host> = None;

fn host() -> &'static mut Host {
    unsafe { (*std::ptr::addr_of_mut!(HOST)).as_mut().expect("voxide_host::init not called") }
}

fn parse_tape(path: &Path) -> (Vec<TapePoint>, Vec<MousePoint>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (Vec::new(), Vec::new());
    };
    let parse_num = |s: &str| -> Option<i32> {
        if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            i32::from_str_radix(h, 16).ok()
        } else {
            s.parse::<i32>().ok()
        }
    };
    let mut out = Vec::new();
    let mut mouse = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }
        // Scripted mouse directives:
        //   mouse <frame> <x> <y> [buttons_mask]
        //   wheel <frame> <delta>
        if parts[0].eq_ignore_ascii_case("mouse") && parts.len() >= 4 {
            let (Some(frame), Some(x), Some(y)) = (
                parts[1].parse::<u32>().ok(),
                parse_num(parts[2]),
                parse_num(parts[3]),
            ) else {
                continue;
            };
            let buttons = if parts.len() >= 5 {
                parse_num(parts[4]).unwrap_or(0).clamp(0, 3) as u8
            } else {
                0
            };
            mouse.push(MousePoint {
                frame,
                x: x.clamp(0, 319) as i16,
                y: y.clamp(0, 239) as i16,
                buttons,
                wheel: 0,
            });
            continue;
        }
        if parts[0].eq_ignore_ascii_case("wheel") && parts.len() >= 3 {
            let (Some(frame), Some(delta)) =
                (parts[1].parse::<u32>().ok(), parse_num(parts[2]))
            else {
                continue;
            };
            mouse.push(MousePoint {
                frame,
                x: 0,
                y: 0,
                buttons: 0,
                wheel: delta,
            });
            continue;
        }
        if parts.len() < 2 {
            continue;
        }
        let Ok(frame) = parts[0].parse::<u32>() else {
            continue;
        };
        let Some(buttons) = parse_num(parts[1]) else {
            continue;
        };
        let sticks = if parts.len() >= 6 {
            Some([
                parse_num(parts[2]).unwrap_or(128) as u8,
                parse_num(parts[3]).unwrap_or(128) as u8,
                parse_num(parts[4]).unwrap_or(128) as u8,
                parse_num(parts[5]).unwrap_or(128) as u8,
            ])
        } else {
            None
        };
        out.push(TapePoint {
            frame,
            buttons: buttons.clamp(0, 0xffff) as u16,
            sticks,
        });
    }
    out.sort_by_key(|p| p.frame);
    mouse.sort_by_key(|p| p.frame);
    (out, mouse)
}

pub fn init(mut cfg: Config) {
    let assets = cfg.assets_dir.clone().or_else(find_assets_dir);
    let disc = build_disc(assets.as_deref());
    let card = CardState::open(cfg.card_path.clone());
    let (tape, mouse_tape) = cfg
        .input_script
        .as_deref()
        .map(parse_tape)
        .unwrap_or_default();
    let default_scale_pref = if cfg!(feature = "legacy-win98") { 0 } else { 3 };
    let scale = Sdl::scale_value(cfg.scale.unwrap_or(default_scale_pref), 320, 240);
    let (init_w, init_h, init_scale) = match cfg.window_size {
        Some((w, hh)) if w > 0 && hh > 0 => (w as usize, hh as usize, 1usize),
        _ => (320usize, 240usize, scale),
    };
    let mut sdl: Option<Sdl> = None;
    let mut hidden_sdl: Option<Sdl> = None;
    let mut pc_gl: Option<crate::gl_gpu::PcGl> = None;
    if !cfg.headless {
        let mut made_gl = false;
        match Sdl::new_gl("VoXide Deluxe - PC Port", init_w, init_h, init_scale, false) {
            Ok(mut s) => match crate::gl_gpu::PcGl::new() {
                Ok(gl) => {
                    if cfg.render_mode == RenderMode::Ps1 && cfg.widescreen {
                        s.set_display_aspect(16, 9);
                    }
                    if cfg.fullscreen {
                        s.set_fullscreen(true);
                    }
                    s.set_relative_mouse(true);
                    s.show_cursor(false);
                    pc_gl = Some(gl);
                    sdl = Some(s);
                    made_gl = true;
                }
                Err(e) => {
                    eprintln!("voxide-host: GL renderer init failed ({e}); using SDL renderer");
                }
            },
            Err(e) => {
                eprintln!("voxide-host: GL window init failed ({e}); using SDL renderer");
            }
        }
        if !made_gl {
            // Without an OpenGL context the PC renderer cannot run.
            cfg.render_mode = RenderMode::Ps1;
            if cfg.res_scale > 1 || cfg.widescreen {
                Sdl::set_scale_quality(1);
            }
            let (aw, ah) = if cfg.widescreen { (16, 9) } else { (4, 3) };
            match Sdl::new_scaled("VoXide Deluxe - PC Port", 320, 240, false, scale) {
                Ok(mut s) => {
                    if cfg.widescreen {
                        s.set_display_aspect(aw, ah);
                    }
                    if cfg.fullscreen {
                        s.set_fullscreen(true);
                    }
                    s.set_relative_mouse(true);
                    s.show_cursor(false);
                    sdl = Some(s);
                }
                Err(e) => {
                    eprintln!("voxide-host: window init failed ({e}); running headless");
                }
            }
        }
    } else if cfg.render_mode == RenderMode::Pc {
        match Sdl::new_gl("VoXide Deluxe - PC Port", 320, 240, 1, true) {
            Ok(s) => match crate::gl_gpu::PcGl::new() {
                Ok(gl) => {
                    hidden_sdl = Some(s);
                    pc_gl = Some(gl);
                }
                Err(e) => {
                    eprintln!("voxide-host: headless GL init failed ({e}); using PS1 renderer");
                    cfg.render_mode = RenderMode::Ps1;
                }
            },
            Err(e) => {
                eprintln!("voxide-host: headless GL window failed ({e}); using PS1 renderer");
                cfg.render_mode = RenderMode::Ps1;
            }
        }
    }
    let mixer = if cfg.headless { None } else { Some(sdl::Mixer::new()) };
    // std::env::temp_dir() panics on Windows 98 (GetTempPathW fails, error 87).
    let temp = if cfg!(feature = "legacy-win98") {
        PathBuf::from("C:\\WINDOWS\\TEMP")
    } else {
        std::env::temp_dir()
    };
    let audio_dir = temp.join(format!("voxide-pc-audio-{}", std::process::id()));
    let _ = fs::create_dir_all(&audio_dir);
    let agent = match cfg.agent_listen.as_deref() {
        Some(addr) => match agent::AgentServer::bind(addr) {
            Ok(srv) => {
                eprintln!("voxide-host: agent listening on {}", srv.local_addr());
                Some(srv)
            }
            Err(e) => {
                eprintln!("voxide-host: agent server disabled ({e})");
                None
            }
        },
        None => None,
    };
    let host = Host {
        cfg,
        start: Instant::now(),
        sdl,
        hidden_sdl,
        pc_gl,
        last_display_y: 0,
        keys: [false; 512],
        text_mode: false,
        text_queue: Vec::new(),
        mouse_buttons: 0,
        mouse_dx: 0.0,
        mouse_dy: 0.0,
        ui_active: false,
        ui_win_pos: None,
        ui_pos: None,
        ui_prev_pos: None,
        ui_moved: false,
        ui_left_clicks: 0,
        ui_right_clicks: 0,
        ui_wheel: 0,
        ui_virtual_buttons: 0,
        ui_virtual_wheel_pending: 0,
        mouse_direct: true,
        mouse_direct_game: true,
        pc_menu: crate::pc_menu::PcMenu::new(),
        last_frame: Vec::new(),
        last_w: 0,
        last_h: 0,
        pause_offset: Duration::ZERO,
        clock_offset: 0.0,
        render_pacing: false,
        last_frame_at: None,
        menu_open_vblank: 0,
        menu_pause_start: None,
        menu_key_events: Vec::new(),
        menu_left_clicks: 0,
        menu_right_clicks: 0,
        menu_wheel: 0,
        menu_win_pos: None,
        menu_mouse: None,
        agent,
        agent_ready: false,
        agent_clock: 0,
        agent_run_frames: 0,
        agent_pad: None,
        agent_pad_frames: 0,
        agent_snapshot: voxide_agent::Snapshot::new(),
        agent_snapshot_seq: 0,
        agent_names: vec!["?".to_string(); 128],
        agent_mouse_pos: None,
        agent_mouse_buttons: 0,
        agent_mouse_clicks_left: 0,
        agent_mouse_clicks_right: 0,
        agent_mouse_wheel: 0,
        tape,
        mouse_tape,
        gamepad: PadRaw::default(),
        pad: PadInput::default(),
        present_count: 0,
        bench_last: None,
        bench_sum_ms: 0.0,
        bench_min_ms: f64::MAX,
        bench_max_ms: 0.0,
        bench_count: 0,
        shot_written: false,
        disc,
        card,
        mixer,
        xa_cache: HashMap::new(),
        sfx_written: HashMap::new(),
        audio_dir,
    };
    unsafe { *std::ptr::addr_of_mut!(HOST) = Some(host) };
    pump_events();
    build_pad();
}

/// PC-exclusive enhancement configuration, read by the host GPU shim when it
/// creates the renderer (and safe to call before `init`).
pub fn enhance_config() -> (u32, bool, bool, bool) {
    let h = unsafe { (*std::ptr::addr_of!(HOST)).as_ref() };
    match h {
        Some(h) => (
            u32::from(h.cfg.res_scale.clamp(1, 4)),
            h.cfg.geometry_correction,
            h.cfg.texture_filter,
            h.cfg.widescreen,
        ),
        None => (1, false, false, false),
    }
}

/// True when the modern PC OpenGL renderer is active and usable.
pub fn pc_renderer() -> bool {
    let h = unsafe { (*std::ptr::addr_of!(HOST)).as_ref() };
    match h {
        Some(h) => h.cfg.render_mode == RenderMode::Pc && h.pc_gl.is_some(),
        None => false,
    }
}

/// Output framebuffer size for the PC renderer. Interactive: the window's
/// drawable size (so resizing the window resizes the framebuffer). Headless:
/// native size * resolution multiplier for deterministic captures.
fn pc_output_size(h: &Host) -> (usize, usize) {
    if let Some((w, hh)) = h.cfg.window_size {
        if w > 0 && hh > 0 {
            return (w as usize, hh as usize);
        }
    }
    if let Some(sdl) = h.sdl.as_ref() {
        let (w, hh) = sdl.drawable_size();
        if w > 0 && hh > 0 {
            return (w as usize, hh as usize);
        }
    }
    let s = h.cfg.res_scale.clamp(1, 4) as usize;
    let nw = if h.cfg.widescreen { 426 } else { 320 };
    (nw * s, 240 * s)
}

/// Display aspect ratio currently used for presentation and mouse mapping.
fn active_aspect(h: &Host) -> (usize, usize) {
    if h.cfg.render_mode == RenderMode::Pc {
        (game_width() as usize, 240)
    } else if h.cfg.widescreen {
        (16, 9)
    } else {
        (4, 3)
    }
}

/// Native 240-line framebuffer width matching an output drawable aspect.
/// Clamped to PS1 command/coordinate limits (320..1023).
fn pc_native_width(ow: u64, oh: u64) -> u16 {
    if ow == 0 || oh == 0 {
        return 320;
    }
    ((ow * 240) / oh).clamp(320, 1023) as u16
}

/// Logical game framebuffer width in native pixels. PS1/4:3 mode uses 320,
/// PS1 widescreen uses 426; PC mode derives it from the window aspect so the
/// game renders edge-to-edge at any window size (e.g. 32:9 -> 853x240).
pub fn game_width() -> u16 {
    let h = unsafe { (*std::ptr::addr_of!(HOST)).as_ref() };
    let Some(h) = h else {
        return 320;
    };
    if h.cfg.render_mode == RenderMode::Pc {
        if h.sdl.is_some() || h.cfg.window_size.is_some() {
            let (ow, oh) = pc_output_size(h);
            if ow > 0 && oh > 0 {
                return pc_native_width(ow as u64, oh as u64);
            }
        }
        return if h.cfg.widescreen { 426 } else { 320 };
    }
    if h.cfg.widescreen { 426 } else { 320 }
}

/// Horizontal offset that centres the 320px logical UI in the active frame.
fn ui_offset_x() -> f32 {
    (f32::from(game_width()) - 320.0) * 0.5
}

fn host_clock_rate(h: &Host) -> f64 {
    60.0 * h.cfg.speed.max(0.01)
}

fn vblank_count_host(h: &Host) -> u32 {
    if h.agent.is_some() {
        return h.agent_clock;
    }
    let elapsed = h.start.elapsed().saturating_sub(h.pause_offset);
    let v = elapsed.as_secs_f64() * host_clock_rate(h) + h.clock_offset;
    if v <= 0.0 {
        0
    } else if v >= u32::MAX as f64 {
        u32::MAX
    } else {
        v as u32
    }
}

pub fn vblank_count() -> u32 {
    vblank_count_host(host())
}

pub fn next_vblank_time(current: u32) -> Instant {
    let h = host();
    let period = 1.0 / host_clock_rate(h);
    h.start
        + h.pause_offset
        + Duration::from_secs_f64((current as f64 + 1.0) * period)
}

/// Tell the host whether the game is in live gameplay where the render frame
/// rate may be decoupled from the 60 Hz simulation clock.
pub fn set_render_pacing(on: bool) {
    let h = host();
    if h.render_pacing != on {
        h.render_pacing = on;
        h.last_frame_at = None;
    }
}

/// True when the world loop may render frames between simulation ticks.
pub fn frame_rate_unlocked() -> bool {
    let h = host();
    h.render_pacing && (h.cfg.fps_limit == 0 || h.cfg.fps_limit > 60)
}

/// Q8 fraction (0..255) of the current 60 Hz simulation tick interval.
pub fn frame_alpha() -> i32 {
    let h = host();
    let elapsed = h.start.elapsed().saturating_sub(h.pause_offset);
    let phase = elapsed.as_secs_f64() * host_clock_rate(h) + h.clock_offset;
    let frac = phase - phase.floor();
    (frac * 256.0).floor().clamp(0.0, 255.0) as i32
}

pub fn wait_next_vblank() {
    if host().agent.is_some() {
        wait_next_vblank_agent();
        return;
    }
    if host().pc_menu.open {
        pc_menu_run();
    }
    pump_events();
    if host().pc_menu.open {
        pc_menu_run();
    }
    let pacing = host().render_pacing;
    let fps = if pacing { host().cfg.fps_limit } else { 60 };
    if pacing && fps == 0 {
        pump_events();
        if host().pc_menu.open {
            pc_menu_run();
        }
        build_pad();
        let h = host();
        h.last_frame_at = Some(Instant::now());
        return;
    }
    let period = {
        let h = host();
        let rate = (if fps == 0 { 60 } else { fps }) as f64 * h.cfg.speed.max(0.01);
        Duration::from_secs_f64(1.0 / rate.max(1.0))
    };
    let target = {
        let h = host();
        h.last_frame_at.map(|last| last + period)
    };
    if let Some(target) = target {
        loop {
            let now = Instant::now();
            if now >= target {
                break;
            }
            let remain = target - now;
            if remain > Duration::from_micros(400) {
                std::thread::sleep(remain - Duration::from_micros(250));
            } else {
                std::hint::spin_loop();
            }
        }
    }
    {
        let h = host();
        h.last_frame_at = Some(Instant::now());
    }
    pump_events();
    if host().pc_menu.open {
        pc_menu_run();
    }
    build_pad();
}

/// Present a software-rendered ARGB frame through the GL window when
/// available (or the SDL renderer fallback), with aspect-correct scaling.
fn present_argb_to_sdl(h: &mut Host, argb: &[u32], w: usize, hh: usize) {
    let drawable = h.sdl.as_ref().and_then(|s| {
        if s.has_gl() {
            let (ow, oh) = s.drawable_size();
            (ow > 0 && oh > 0).then_some((ow as usize, oh as usize))
        } else {
            None
        }
    });
    if let Some((ow, oh)) = drawable {
        let (aw, ah) = active_aspect(h);
        let linear = h.cfg.render_mode == RenderMode::Pc
            || h.cfg.res_scale > 1
            || h.cfg.widescreen;
        if let (Some(gl), Some(sdl)) = (h.pc_gl.as_mut(), h.sdl.as_ref()) {
            gl.present_argb(argb, w, hh, aw, ah, ow, oh, linear);
            sdl.gl_swap_window();
            return;
        }
    }
    if let Some(sdl) = h.sdl.as_mut() {
        sdl.present_sized(argb, w, hh);
    }
}

fn open_pc_menu(h: &mut Host) {
    h.pc_menu.open_menu();
    if h.cfg.render_mode == RenderMode::Pc && h.sdl.is_some() && h.pc_gl.is_some() {
        let dy = h.last_display_y;
        if let Some((argb, w, hh)) = h.pc_gl.as_mut().and_then(|gl| gl.read_display_argb(dy)) {
            h.last_frame = argb;
            h.last_w = w;
            h.last_h = hh;
        }
    }
    if let Some(sdl) = h.sdl.as_mut() {
        sdl.set_relative_mouse(false);
        sdl.show_cursor(false);
    }
    h.mouse_dx = 0.0;
    h.mouse_dy = 0.0;
    h.menu_pause_start = Some(Instant::now());
    h.menu_open_vblank = vblank_count_host(h);
    h.last_frame_at = None;
    h.menu_key_events.clear();
    h.menu_left_clicks = 0;
    h.menu_right_clicks = 0;
    h.menu_wheel = 0;
    if let Some(sdl) = h.sdl.as_ref() {
        let (mx, my) = sdl.mouse_state();
        h.menu_win_pos = Some((mx as f32, my as f32));
        let win = sdl.window_size();
        h.menu_mouse = h
            .menu_win_pos
            .and_then(|(x, y)| map_window_to_menu(x, y, win));
    }
}

fn close_pc_menu(h: &mut Host) {
    h.pc_menu.open = false;
    h.pc_menu.rebind = None;
    h.pc_menu.dirty = false;
    if let Some(start) = h.menu_pause_start.take() {
        h.pause_offset += start.elapsed();
    }
    // Rate may have changed while paused: resume from the exact VBlank count
    // we froze on so the game clock neither jumps nor catches up.
    let elapsed = h.start.elapsed().saturating_sub(h.pause_offset);
    let raw = elapsed.as_secs_f64() * host_clock_rate(h);
    h.clock_offset = f64::from(h.menu_open_vblank) - raw;
    h.last_frame_at = None;
    h.menu_key_events.clear();
    h.menu_left_clicks = 0;
    h.menu_right_clicks = 0;
    h.menu_wheel = 0;
    if h.cfg.render_mode == RenderMode::Ps1 {
        let scale = usize::from(h.cfg.res_scale.clamp(1, 4));
        let want_w = if h.cfg.widescreen { 426 } else { 320 } * scale;
        let want_h = 240 * scale;
        if !h.last_frame.is_empty() && h.last_w > 0 && h.last_h > 0 && (h.last_w != want_w || h.last_h != want_h) {
            let fitted = fit_frame_to_size(&h.last_frame, h.last_w, h.last_h, want_w, want_h);
            h.last_frame = fitted;
            h.last_w = want_w;
            h.last_h = want_h;
        }
    }
    if let Some(sdl) = h.sdl.as_ref() {
        sdl.set_relative_mouse(!h.ui_active);
        sdl.show_cursor(false);
    }
    if !h.last_frame.is_empty() && h.last_w > 0 && h.last_h > 0 {
        let frame = h.last_frame.clone();
        let (lw, lh) = (h.last_w, h.last_h);
        present_argb_to_sdl(h, &frame, lw, lh);
    }
}

fn render_pc_menu(h: &mut Host) {
    let (w, hh) = if h.cfg.render_mode == RenderMode::Pc {
        if let Some(sdl) = h.sdl.as_ref() {
            let (ow, oh) = sdl.drawable_size();
            if ow > 0 && oh > 0 {
                (ow as usize, oh as usize)
            } else {
                let scale = usize::from(h.cfg.res_scale.clamp(1, 4));
                (320 * scale, 240 * scale)
            }
        } else {
            let scale = usize::from(h.cfg.res_scale.clamp(1, 4));
            let nw = if h.cfg.widescreen { 426 } else { 320 };
            (nw * scale, 240 * scale)
        }
    } else {
        let scale = usize::from(h.cfg.res_scale.clamp(1, 4));
        let nw = if h.cfg.widescreen { 426 } else { 320 };
        (nw * scale, 240 * scale)
    };
    let base = if h.last_frame.is_empty() || h.last_w == 0 || h.last_h == 0 {
        vec![0u32; w * hh]
    } else if h.last_w == w && h.last_h == hh {
        h.last_frame.clone()
    } else {
        fit_frame_to_size(&h.last_frame, h.last_w, h.last_h, w, hh)
    };
    let mut argb = base;
    pc_menu::draw_overlay(&mut argb, w, hh, &h.cfg, &h.pc_menu);
    present_argb_to_sdl(h, &argb, w, hh);
}

/// Resample a frozen game frame to a new display size for the F2 overlay,
/// preserving aspect with black bars (toggling widescreen/resolution while
/// paused never stretches the menu or preview).
fn fit_frame_to_size(src: &[u32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u32> {
    let mut out = vec![0u32; dw * dh];
    if sw == 0 || sh == 0 || src.len() < sw * sh {
        return out;
    }
    let src_aspect = sw as f64 / sh as f64;
    let dst_aspect = dw as f64 / dh as f64;
    let (rw, rh) = if dst_aspect > src_aspect {
        (dh as f64 * src_aspect, dh as f64)
    } else {
        (dw as f64, dw as f64 / src_aspect)
    };
    let rx = ((dw as f64 - rw) * 0.5).round() as i64;
    let ry = ((dh as f64 - rh) * 0.5).round() as i64;
    let rw_i = rw.round().max(1.0) as i64;
    let rh_i = rh.round().max(1.0) as i64;
    for y in 0..dh as i64 {
        for x in 0..dw as i64 {
            let lx = x - rx;
            let ly = y - ry;
            if lx < 0 || ly < 0 || lx >= rw_i || ly >= rh_i {
                continue;
            }
            let sx = ((lx * sw as i64) / rw_i).clamp(0, sw as i64 - 1) as usize;
            let sy = ((ly * sh as i64) / rh_i).clamp(0, sh as i64 - 1) as usize;
            out[(y as usize) * dw + x as usize] = src[sy * sw + sx];
        }
    }
    out
}

fn pc_menu_run() {
    loop {
        pump_events();
        let (keys, left, right, wheel) = {
            let h = host();
            let keys = core::mem::take(&mut h.menu_key_events);
            (
                keys,
                core::mem::take(&mut h.menu_left_clicks) > 0,
                core::mem::take(&mut h.menu_right_clicks) > 0,
                core::mem::take(&mut h.menu_wheel),
            )
        };
        let old_display = {
            let h = host();
            (
                h.cfg.widescreen,
                h.cfg.scale,
                h.cfg.fullscreen,
                h.cfg.render_mode,
            )
        };
        let res = {
            let h = host();
            pc_menu::handle_input(&mut h.pc_menu, &mut h.cfg, &keys, left, right, wheel)
        };
        let h = host();
        if res.changed {
            let eff = h.mouse_direct_game && h.cfg.mouse_look_direct;
            if eff != h.mouse_direct {
                h.mouse_direct = eff;
                h.mouse_dx = 0.0;
                h.mouse_dy = 0.0;
            }
            if h.cfg.render_mode == RenderMode::Pc && h.pc_gl.is_none() {
                h.cfg.render_mode = RenderMode::Ps1;
            }
            let new_display = (
                h.cfg.widescreen,
                h.cfg.scale,
                h.cfg.fullscreen,
                h.cfg.render_mode,
            );
            if new_display != old_display {
                Sdl::set_scale_quality(if h.cfg.res_scale > 1 || h.cfg.widescreen {
                    1
                } else {
                    0
                });
                let mode_changed = new_display.3 != old_display.3;
                let scale_changed = new_display.1 != old_display.1;
                let fs_changed = new_display.2 != old_display.2;
                let wide_changed = new_display.0 != old_display.0;
                if let Some(sdl) = h.sdl.as_mut() {
                    if h.cfg.render_mode == RenderMode::Ps1 {
                        let (aw, ah) = if h.cfg.widescreen {
                            (16, 9)
                        } else {
                            (4, 3)
                        };
                        if wide_changed || mode_changed {
                            sdl.set_display_aspect(aw, ah);
                        }
                        if scale_changed || fs_changed || mode_changed {
                            sdl.apply_display(h.cfg.scale.unwrap_or(3), h.cfg.fullscreen);
                        }
                    } else {
                        if fs_changed || mode_changed {
                            sdl.set_fullscreen(h.cfg.fullscreen);
                        }
                        if scale_changed && !h.cfg.fullscreen {
                            sdl.apply_display(h.cfg.scale.unwrap_or(3), false);
                        }
                    }
                }
                if mode_changed {
                    h.last_frame.clear();
                    h.last_w = 0;
                    h.last_h = 0;
                }
            }
            save_settings(&h.cfg);
            h.pc_menu.dirty = true;
        }
        if res.redraw {
            h.pc_menu.dirty = true;
        }
        if res.close {
            close_pc_menu(h);
            return;
        }
        if h.pc_menu.dirty {
            render_pc_menu(h);
            h.pc_menu.dirty = false;
        }
        std::thread::sleep(Duration::from_millis(6));
    }
}

fn wait_next_vblank_agent() {
    loop {
        agent_pump_io();
        let h = host();
        if h.agent_ready && h.agent_run_frames == 0 {
            agent_flush_state();
            std::thread::sleep(Duration::from_micros(200));
            continue;
        }
        if h.agent_ready && h.agent_run_frames != u32::MAX {
            h.agent_run_frames = h.agent_run_frames.saturating_sub(1);
        }
        h.agent_clock = h.agent_clock.wrapping_add(1);
        break;
    }
    pump_events();
    build_pad();
}

fn agent_flush_state() {
    let h = host();
    let seq = h.agent_snapshot_seq;
    let need = h
        .agent
        .as_ref()
        .map(|srv| srv.has_client() && srv.last_sent_seq != seq)
        .unwrap_or(false);
    if !need {
        return;
    }
    let json = {
        let names = &h.agent_names;
        let mouse = h.agent_mouse_pos.or_else(|| {
            h.ui_pos.map(|(x, y)| (x.round() as i16, y.round() as i16))
        });
        agent::state_json(&h.agent_snapshot, names, mouse, h.agent_mouse_buttons)
    };
    if let Some(srv) = h.agent.as_mut() {
        srv.send(&json);
        srv.last_sent_seq = seq;
    }
}

fn agent_pump_io() {
    let h = host();
    let (cmds, new_client) = {
        let Some(srv) = h.agent.as_mut() else {
            return;
        };
        let mut cmds = Vec::new();
        let nc = srv.poll(&mut cmds);
        (cmds, nc)
    };
    let mut force_send = false;
    let send_now = new_client && h.agent_ready;
    for cmd in cmds {
        match cmd {
            agent::AgentCommand::State => force_send = true,
            agent::AgentCommand::Quit => cleanup_and_exit(0),
            agent::AgentCommand::Step {
                frames,
                buttons,
                lx,
                ly,
                rx,
                ry,
            } => {
                h.agent_pad = Some(PadInput {
                    buttons,
                    lx,
                    ly,
                    rx,
                    ry,
                });
                h.agent_pad_frames = frames;
                h.agent_run_frames = frames;
            }
            agent::AgentCommand::Mouse {
                x,
                y,
                buttons,
                click_left,
                click_right,
                wheel,
            } => {
                if let (Some(x), Some(y)) = (x, y) {
                    h.agent_mouse_pos = Some((x.clamp(0, 319), y.clamp(0, 239)));
                } else if x.is_some() || y.is_some() {
                    let (nx, ny) = h.agent_mouse_pos.unwrap_or((160, 120));
                    h.agent_mouse_pos = Some((x.unwrap_or(nx).clamp(0, 319), y.unwrap_or(ny).clamp(0, 239)));
                }
                if let Some(b) = buttons {
                    let b = b & 3;
                    let pressed = b & !h.agent_mouse_buttons;
                    if pressed & 1 != 0 {
                        h.agent_mouse_clicks_left = h.agent_mouse_clicks_left.saturating_add(1);
                    }
                    if pressed & 2 != 0 {
                        h.agent_mouse_clicks_right = h.agent_mouse_clicks_right.saturating_add(1);
                    }
                    h.agent_mouse_buttons = b;
                }
                if click_left {
                    h.agent_mouse_clicks_left = h.agent_mouse_clicks_left.saturating_add(1);
                }
                if click_right {
                    h.agent_mouse_clicks_right = h.agent_mouse_clicks_right.saturating_add(1);
                }
                h.agent_mouse_wheel += wheel;
            }
        }
    }
    if send_now || force_send {
        let json = {
            let names = &h.agent_names;
            let mouse = h.agent_mouse_pos.or_else(|| {
                h.ui_pos.map(|(x, y)| (x.round() as i16, y.round() as i16))
            });
            agent::state_json(&h.agent_snapshot, names, mouse, h.agent_mouse_buttons)
        };
        if let Some(srv) = h.agent.as_mut() {
            srv.send(&json);
            srv.last_sent_seq = h.agent_snapshot_seq;
        }
    }
}

/// Agent I/O public hooks (called by `psx-io` from the game loop).
pub fn agent_set_ready() {
    let h = host();
    if !h.agent_ready {
        h.agent_ready = true;
        h.agent_run_frames = 0;
        // The world loop's fixed-step clock expects at least one VBlank tick
        // to be due before its first frame; release it once here.
        h.agent_clock = h.agent_clock.wrapping_add(1);
    }
}

pub fn agent_publish(snap: &voxide_agent::Snapshot) {
    let h = host();
    h.agent_snapshot = *snap;
    h.agent_snapshot_seq = h.agent_snapshot_seq.wrapping_add(1);
}

pub fn agent_set_item_name(id: u8, name: &str) {
    let h = host();
    if (id as usize) < h.agent_names.len() {
        h.agent_names[id as usize] = name.to_string();
    }
}

pub fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

pub fn skip_intro() -> bool {
    host().cfg.skip_intro
}

/// Poll SDL events/gamepad into the input state; mouse deltas accumulate
/// across the frame and are consumed when the next pad snapshot is built.
fn pump_events() {
    let h = host();
    let mut events = Vec::new();
    let mut win_size = (0, 0);
    if let Some(sdl) = h.sdl.as_mut() {
        events = sdl.poll_events();
        win_size = sdl.window_size();
    }
    let mut gamepad = PadRaw::default();
    if let Some(sdl) = h.sdl.as_mut() {
        gamepad = sdl.poll_pad();
    }
    h.gamepad = gamepad;
    for ev in &events {
        match ev {
            Event::Quit => cleanup_and_exit(0),
            Event::Key { sc, down, .. } => {
                if *sc >= 0 && (*sc as usize) < h.keys.len() {
                    let was = h.keys[*sc as usize];
                    h.keys[*sc as usize] = *down;
                    if *down && !was {
                        if *sc == sdl::SC_F2 && !h.pc_menu.open {
                            open_pc_menu(h);
                        } else if h.pc_menu.open {
                            h.menu_key_events.push(*sc);
                        } else if h.text_mode {
                            match *sc {
                                sdl::SC_BACKSPACE => h.text_queue.push(8),
                                sdl::SC_RETURN => h.text_queue.push(10),
                                sdl::SC_ESCAPE => h.text_queue.push(27),
                                _ => {}
                            }
                        }
                    }
                }
            }
            Event::Text(ch) => {
                if h.text_mode && ch.is_ascii() {
                    let c = *ch as u32;
                    if (0x20..=0x7e).contains(&c) {
                        h.text_queue.push(c as u8);
                    }
                }
            }
            Event::MouseMove { dx, dy, x, y, .. } => {
                h.mouse_dx += *dx as f64;
                h.mouse_dy += *dy as f64;
                h.ui_win_pos = Some((*x as f32, *y as f32));
                if h.pc_menu.open {
                    h.menu_win_pos = Some((*x as f32, *y as f32));
                }
            }
            Event::MouseButton { button, down } => {
                if *down && h.pc_menu.open {
                    match *button {
                        1 => h.menu_left_clicks = h.menu_left_clicks.saturating_add(1),
                        3 => h.menu_right_clicks = h.menu_right_clicks.saturating_add(1),
                        _ => {}
                    }
                }
                if *down && h.ui_active && !h.pc_menu.open {
                    match *button {
                        1 => h.ui_left_clicks = h.ui_left_clicks.saturating_add(1),
                        3 => h.ui_right_clicks = h.ui_right_clicks.saturating_add(1),
                        _ => {}
                    }
                }
                let bit = match *button {
                    1 => 1,
                    3 => 2,
                    _ => 0,
                };
                if bit != 0 {
                    if *down {
                        h.mouse_buttons |= bit;
                    } else {
                        h.mouse_buttons &= !bit;
                    }
                }
            }
            Event::Wheel { y } => {
                if h.pc_menu.open {
                    h.menu_wheel += *y;
                } else if h.ui_active {
                    h.ui_wheel += *y;
                }
            }
            _ => {}
        }
    }
    if h.ui_active && h.sdl.is_some() && !h.pc_menu.open {
        h.ui_pos = h
            .ui_win_pos
            .and_then(|(x, y)| map_window_to_game(x, y, win_size));
    }
    if h.pc_menu.open {
        h.menu_mouse = h
            .menu_win_pos
            .and_then(|(x, y)| map_window_to_menu(x, y, win_size));
    }
}

fn map_window_to_menu(x: f32, y: f32, win: (i32, i32)) -> Option<(f32, f32)> {
    let h = host();
    let (ww, wh) = win;
    if ww <= 0 || wh <= 0 {
        return None;
    }
    if h.cfg.render_mode == RenderMode::Pc {
        // In PC mode the F2 menu buffer is the window drawable itself and
        // draw_overlay uses an integer 320x240 UI scale centred in it.
        let (dw, dh) = h
            .sdl
            .as_ref()
            .map(|s| s.drawable_size())
            .unwrap_or((ww, wh));
        if dw <= 0 || dh <= 0 {
            return None;
        }
        let px = x * dw as f32 / ww as f32;
        let py = y * dh as f32 / wh as f32;
        let sy = (dh / 240).max(1) as f32;
        let ox = ((dw as f32 - 320.0 * sy) * 0.5).max(0.0);
        let oy = ((dh as f32 - 240.0 * sy) * 0.5).max(0.0);
        return Some(((px - ox) / sy, (py - oy) / sy));
    }
    let (aw, ah) = active_aspect(h);
    let (dx, dy, dw, dh) = sdl::fit_aspect_rect(ww, wh, aw, ah);
    if dw <= 0 || dh <= 0 {
        return None;
    }
    if x < dx as f32 || x >= (dx + dw) as f32 || y < dy as f32 || y >= (dy + dh) as f32 {
        return None;
    }
    let gw = f32::from(game_width());
    let gx = (x - dx as f32) * gw / dw as f32;
    let gy = (y - dy as f32) * 240.0 / dh as f32;
    Some((gx - (gw - 320.0) / 2.0, gy))
}

fn map_window_to_game(x: f32, y: f32, win: (i32, i32)) -> Option<(f32, f32)> {
    let h = host();
    let (ww, wh) = win;
    if ww <= 0 || wh <= 0 {
        return None;
    }
    let (aw, ah) = active_aspect(h);
    let (dx, dy, dw, dh) = sdl::fit_aspect_rect(ww, wh, aw, ah);
    if dw <= 0 || dh <= 0 {
        return None;
    }
    if x < dx as f32 || x >= (dx + dw) as f32 || y < dy as f32 || y >= (dy + dh) as f32 {
        return None;
    }
    let gw = f32::from(game_width());
    Some((
        (x - dx as f32) * gw / dw as f32,
        (y - dy as f32) * 240.0 / dh as f32,
    ))
}

/// Q8 PS1-angle units per mouse pixel at 100% sensitivity: 512 Q8 units is
/// 0.176 degrees per pixel (a 500 px flick turns ~88 degrees).
pub const MOUSE_LOOK_Q8_PER_PX: f64 = 512.0;

/// Convert raw relative mouse pixels into a Q8 camera angle delta (yaw,
/// pitch). Pitch is negated so mouse-down looks down.
pub fn mouse_look_delta(dx: f64, dy: f64, sensitivity: f64) -> (i32, i32) {
    let k = MOUSE_LOOK_Q8_PER_PX * sensitivity;
    let yaw = (dx * k).round() as i32;
    let pitch = (-dy * k).round() as i32;
    (yaw, pitch)
}

/// Live gameplay mouse look is direct (uncapped by the stick's max turn
/// rate) unless the game switches to PS1 stick mode for demo recording.
pub fn set_mouse_look_direct(on: bool) {
    let h = host();
    h.mouse_direct_game = on;
    let effective = on && h.cfg.mouse_look_direct;
    if h.mouse_direct != effective {
        h.mouse_direct = effective;
        h.mouse_dx = 0.0;
        h.mouse_dy = 0.0;
    }
}

/// Take the accumulated direct mouse-look delta (Q8 PS1-angle units) since
/// the last frame. Returns zero when the UI cursor is active or stick mode is
/// in use (the stick path consumes the deltas in `build_pad`).
pub fn take_mouse_look() -> (i32, i32) {
    let h = host();
    if !h.mouse_direct || h.ui_active {
        if h.ui_active {
            h.mouse_dx = 0.0;
            h.mouse_dy = 0.0;
        }
        return (0, 0);
    }
    let dx = core::mem::take(&mut h.mouse_dx);
    let dy = core::mem::take(&mut h.mouse_dy);
    mouse_look_delta(dx, dy, h.cfg.mouse_sensitivity)
}

/// Game-facing mouse UI poll. Activates/deactivates the absolute cursor and
/// returns `(position in 320x240 pixels, moved, left_click, right_click, wheel)`.
/// Enter/leave keyboard text capture (sign editor). While on, keyboard keys
/// are delivered via `poll_text` as ASCII bytes (plus 8 backspace, 10 enter,
/// 27 escape) instead of mapping to the PS1 pad; gamepads still work.
pub fn set_text_mode(on: bool) {
    let h = host();
    if h.text_mode != on {
        h.text_mode = on;
        h.text_queue.clear();
        h.keys = [false; 512];
        if let Some(sdl) = h.sdl.as_mut() {
            if on {
                sdl.start_text_input();
            } else {
                sdl.stop_text_input();
            }
        }
    }
}

/// Pop one captured keyboard text/control byte, or 0 when the queue is empty.
pub fn poll_text() -> u32 {
    let h = host();
    if h.text_queue.is_empty() {
        0
    } else {
        u32::from(h.text_queue.remove(0))
    }
}

pub fn ui_poll(active: bool) -> (Option<(i16, i16)>, bool, bool, bool, i32) {
    pump_events();
    let h = host();
    let want = active && h.cfg.mouse_ui;
    if want != h.ui_active {
        h.ui_active = want;
        if let Some(sdl) = h.sdl.as_mut() {
            sdl.set_relative_mouse(!want);
            sdl.show_cursor(false);
        }
        if want {
            h.ui_prev_pos = None;
            h.ui_moved = true;
            h.mouse_dx = 0.0;
            h.mouse_dy = 0.0;
            if let Some(sdl) = h.sdl.as_ref() {
                let (mx, my) = sdl.mouse_state();
                h.ui_win_pos = Some((mx as f32, my as f32));
                let win = sdl.window_size();
                h.ui_pos = h
                    .ui_win_pos
                    .and_then(|(x, y)| map_window_to_game(x, y, win));
            }
        } else {
            h.ui_pos = None;
            h.ui_prev_pos = None;
            h.ui_moved = false;
        }
        h.ui_left_clicks = 0;
        h.ui_right_clicks = 0;
        h.ui_wheel = 0;
    }
    if !h.ui_active {
        return (None, false, false, false, 0);
    }
    // Headless/scripted virtual cursor: replay `mouse`/`wheel` directives.
    if h.sdl.is_none() && !h.mouse_tape.is_empty() {
        let secs = h.start.elapsed().as_secs_f64() * 60.0 * h.cfg.speed;
        let frame = secs.max(0.0) as u32;
        let mut cur_pos = None;
        let mut cur_buttons = 0u8;
        let mut wheel = 0i32;
        for p in &h.mouse_tape {
            if p.frame > frame {
                break;
            }
            wheel += p.wheel;
            if p.wheel == 0 {
                cur_pos = Some((p.x, p.y));
                cur_buttons = p.buttons;
            }
        }
        if let Some((x, y)) = cur_pos {
            let off = ui_offset_x();
            h.ui_pos = Some((x as f32 + off, y as f32));
        }
        let pressed = cur_buttons & !h.ui_virtual_buttons;
        if pressed & 1 != 0 {
            h.ui_left_clicks = h.ui_left_clicks.saturating_add(1);
        }
        if pressed & 2 != 0 {
            h.ui_right_clicks = h.ui_right_clicks.saturating_add(1);
        }
        h.ui_virtual_buttons = cur_buttons;
        h.ui_wheel += wheel;
        let _ = h.ui_virtual_wheel_pending;
    }
    if h.sdl.is_none() {
        if let Some((x, y)) = h.agent_mouse_pos {
            let off = ui_offset_x();
            h.ui_pos = Some((x as f32 + off, y as f32));
        }
        let clicks_l = core::mem::take(&mut h.agent_mouse_clicks_left);
        let clicks_r = core::mem::take(&mut h.agent_mouse_clicks_right);
        h.ui_left_clicks = h.ui_left_clicks.saturating_add(clicks_l);
        h.ui_right_clicks = h.ui_right_clicks.saturating_add(clicks_r);
        let wheel = core::mem::take(&mut h.agent_mouse_wheel);
        h.ui_wheel += wheel;
    }
    let max_x = f32::from(game_width()) - 1.0;
    let pos = h.ui_pos.map(|(x, y)| {
        (
            x.round().clamp(0.0, max_x) as i16,
            y.round().clamp(0.0, 239.0) as i16,
        )
    });
    let mut moved = h.ui_moved;
    if pos != h.ui_prev_pos {
        moved = true;
        h.ui_prev_pos = pos;
    }
    h.ui_moved = false;
    let left = core::mem::take(&mut h.ui_left_clicks) > 0;
    let right = core::mem::take(&mut h.ui_right_clicks) > 0;
    let wheel = core::mem::take(&mut h.ui_wheel);
    (pos, moved, left, right, wheel)
}

/// Invert the game's per-axis look curve `v * (127 + |v|) / 254`.
fn inv_look_curve(c: f64) -> f64 {
    let c = c.clamp(0.0, 127.0);
    let disc = 127.0 * 127.0 + 4.0 * 254.0 * c;
    ((-127.0 + disc.sqrt()) * 0.5).clamp(0.0, 127.0)
}

/// Map relative mouse pixels to PS1 right-stick bytes. The game runs the
/// stick through its radial deadzone and half-linear response curve; this
/// pre-compensates both so mouse look is linear with no dead zone or jump,
/// and converts mouse-down to look-down.
fn mouse_look_stick(dx: f64, dy: f64, gain: f64) -> (i32, i32) {
    if dx == 0.0 && dy == 0.0 {
        return (128, 128);
    }
    let cx = dx * gain;
    let cy = dy * gain;
    let mut vx = inv_look_curve(cx.abs()) * cx.signum();
    let mut vy = inv_look_curve(cy.abs()) * cy.signum();
    let mut mag = (vx * vx + vy * vy).sqrt();
    if mag > 127.0 {
        let s = 127.0 / mag;
        vx *= s;
        vy *= s;
        mag = 127.0;
    }
    if mag < 0.001 {
        return (128, 128);
    }
    // Invert the game's radial deadzone (inner 60, outer 127) with a small
    // margin so rounding never falls back inside the dead region.
    let raw_mag = 60.0 + mag * 67.0 / 127.0 + 0.75;
    let ox = (vx / mag * raw_mag).round().clamp(-128.0, 127.0) as i32;
    let oy = (vy / mag * raw_mag).round().clamp(-128.0, 127.0) as i32;
    ((128 + ox).clamp(0, 255), (128 + oy).clamp(0, 255))
}

/// Build one pad snapshot from keyboard, mouse, gamepad and the optional tape.
fn build_pad() {
    let h = host();
    let keys = h.keys;
    let gamepad = h.gamepad;
    let bindings = h.cfg.bindings;
    let text_mode = h.text_mode;
    let key = |sc: i32| -> bool {
        !text_mode && sc >= 0 && (sc as usize) < keys.len() && keys[sc as usize]
    };
    let act = |i: usize| -> bool { key(bindings[i]) };
    let mut buttons = 0u16;

    // Movement: remappable WASD drives D-pad + left stick.
    let mut lx: i32 = 128;
    let mut ly: i32 = 128;
    if act(K_FWD) {
        buttons |= BUTTON_UP;
        ly = 0;
    }
    if act(K_BACK) {
        buttons |= BUTTON_DOWN;
        ly = 255;
    }
    if act(K_LEFT) {
        buttons |= BUTTON_LEFT;
        lx = 0;
    }
    if act(K_RIGHT) {
        buttons |= BUTTON_RIGHT;
        lx = 255;
    }

    // Look: gamepad right stick > arrow keys > linear mouse look.
    let mut rx: i32 = 128;
    let mut ry: i32 = 128;
    let mut gamepad_look = false;
    // Buttons.
    if act(K_CROSS) || (bindings[K_CROSS] == sdl::SC_SPACE && key(sdl::SC_RETURN)) {
        buttons |= BUTTON_CROSS;
    }
    if act(K_CIRCLE)
        || (bindings[K_CIRCLE] == sdl::SC_LSHIFT
            && (key(sdl::SC_RSHIFT) || key(sdl::SC_BACKSPACE)))
    {
        buttons |= BUTTON_CIRCLE;
    }
    if act(K_START) || (bindings[K_START] == sdl::SC_TAB && key(sdl::SC_ESCAPE)) {
        buttons |= BUTTON_START;
    }
    if act(K_SELECT) {
        buttons |= BUTTON_SELECT;
    }
    if act(K_L2) {
        buttons |= BUTTON_L2;
    }
    if act(K_R2) {
        buttons |= BUTTON_R2;
    }
    if act(K_L1) {
        buttons |= BUTTON_L1;
    }
    if act(K_R1) {
        buttons |= BUTTON_R1;
    }
    if act(K_L3) {
        buttons |= BUTTON_L3;
    }
    if act(K_R3) {
        buttons |= BUTTON_R3;
    }
    if act(K_TRIANGLE) {
        buttons |= BUTTON_TRIANGLE;
    }
    if act(K_SQUARE) || (bindings[K_SQUARE] == sdl::SC_V && key(sdl::SC_J)) {
        buttons |= BUTTON_SQUARE;
    }
    if !h.ui_active && h.mouse_buttons & 1 != 0 {
        buttons |= BUTTON_R2;
    }
    if !h.ui_active && h.mouse_buttons & 2 != 0 {
        buttons |= BUTTON_L2;
    }

    // Gamepad mapping.
    if gamepad.connected {
        if gamepad.button(sdl::PAD_BUTTON_A) {
            buttons |= BUTTON_CROSS;
        }
        if gamepad.button(sdl::PAD_BUTTON_B) {
            buttons |= BUTTON_CIRCLE;
        }
        if gamepad.button(sdl::PAD_BUTTON_X) {
            buttons |= BUTTON_SQUARE;
        }
        if gamepad.button(sdl::PAD_BUTTON_Y) {
            buttons |= BUTTON_TRIANGLE;
        }
        if gamepad.button(sdl::PAD_BUTTON_BACK) {
            buttons |= BUTTON_SELECT;
        }
        if gamepad.button(sdl::PAD_BUTTON_START) {
            buttons |= BUTTON_START;
        }
        if gamepad.button(sdl::PAD_BUTTON_LEFTSTICK) {
            buttons |= BUTTON_L3;
        }
        if gamepad.button(sdl::PAD_BUTTON_RIGHTSTICK) {
            buttons |= BUTTON_R3;
        }
        if gamepad.button(sdl::PAD_BUTTON_LEFTSHOULDER) {
            buttons |= BUTTON_L1;
        }
        if gamepad.button(sdl::PAD_BUTTON_RIGHTSHOULDER) {
            buttons |= BUTTON_R1;
        }
        if gamepad.button(sdl::PAD_BUTTON_DPAD_UP) {
            buttons |= BUTTON_UP;
        }
        if gamepad.button(sdl::PAD_BUTTON_DPAD_DOWN) {
            buttons |= BUTTON_DOWN;
        }
        if gamepad.button(sdl::PAD_BUTTON_DPAD_LEFT) {
            buttons |= BUTTON_LEFT;
        }
        if gamepad.button(sdl::PAD_BUTTON_DPAD_RIGHT) {
            buttons |= BUTTON_RIGHT;
        }
        if gamepad.axes[sdl::PAD_AXIS_TRIGGERLEFT] > 8000 {
            buttons |= BUTTON_L2;
        }
        if gamepad.axes[sdl::PAD_AXIS_TRIGGERRIGHT] > 8000 {
            buttons |= BUTTON_R2;
        }
        let ax = |v: i16| -> i32 {
            let n = v as i32;
            if n.abs() < 6000 {
                128
            } else {
                (128 + (n * 127 / 32767)).clamp(0, 255)
            }
        };
        let glx = ax(gamepad.axes[sdl::PAD_AXIS_LEFTX]);
        let gly = ax(gamepad.axes[sdl::PAD_AXIS_LEFTY]);
        let grx = ax(gamepad.axes[sdl::PAD_AXIS_RIGHTX]);
        let gry = ax(gamepad.axes[sdl::PAD_AXIS_RIGHTY]);
        if (glx - 128).abs() > 16 {
            lx = glx;
        }
        if (gly - 128).abs() > 16 {
            ly = gly;
        }
        if (grx - 128).abs() > 16 || (gry - 128).abs() > 16 {
            rx = grx;
            ry = gry;
            gamepad_look = true;
        }
    }

    if !gamepad_look {
        let arrow_x = if act(K_LOOK_LEFT) {
            Some(0)
        } else if act(K_LOOK_RIGHT) {
            Some(255)
        } else {
            None
        };
        let arrow_y = if act(K_LOOK_UP) {
            Some(0)
        } else if act(K_LOOK_DOWN) {
            Some(255)
        } else {
            None
        };
        if arrow_x.is_some() || arrow_y.is_some() {
            if let Some(x) = arrow_x {
                rx = x;
            }
            if let Some(y) = arrow_y {
                ry = y;
            }
        } else if !h.ui_active && !h.mouse_direct {
            let gain = 8.0 * h.cfg.mouse_sensitivity;
            let (mx, my) = mouse_look_stick(h.mouse_dx, h.mouse_dy, gain);
            rx = mx;
            ry = my;
        }
    }
    if h.ui_active || !h.mouse_direct {
        h.mouse_dx = 0.0;
        h.mouse_dy = 0.0;
    }

    let mut pad = PadInput {
        buttons,
        lx: lx as u8,
        ly: ly as u8,
        rx: rx as u8,
        ry: ry as u8,
    };
    // Scripted tape overrides keyboard for deterministic replay experiments.
    if !h.tape.is_empty() {
        let secs = h.start.elapsed().as_secs_f64() * 60.0 * h.cfg.speed;
        let frame = secs.max(0.0) as u32;
        let mut active: Option<&TapePoint> = None;
        for p in &h.tape {
            if p.frame <= frame {
                active = Some(p);
            } else {
                break;
            }
        }
        if let Some(p) = active {
            pad.buttons = p.buttons;
            if let Some(s) = p.sticks {
                pad.lx = s[0];
                pad.ly = s[1];
                pad.rx = s[2];
                pad.ry = s[3];
            } else {
                pad.lx = 128;
                pad.ly = 128;
                pad.rx = 128;
                pad.ry = 128;
            }
        }
    }
    if h.agent_pad_frames > 0 {
        if let Some(ap) = h.agent_pad {
            pad = ap;
        }
        h.agent_pad_frames -= 1;
        if h.agent_pad_frames == 0 {
            h.agent_pad = None;
        }
    }
    if h.pc_menu.open {
        pad = PadInput::default();
    }
    h.pad = pad;
}

pub fn pad_input() -> PadInput {
    host().pad
}

/// Measure one rendered+presented benchmark frame. Returns true when the
/// requested measurement window is complete and the report has been written.
fn benchmark_tick(hst: &mut Host, w: usize, h: usize) -> bool {
    const WARMUP: u32 = 60;
    let Some(target) = hst.cfg.benchmark_frames else {
        return false;
    };
    let now = Instant::now();
    let frame = hst.present_count;
    if frame <= WARMUP {
        if frame == WARMUP {
            hst.bench_last = Some(now);
        }
        return false;
    }
    if let Some(prev) = hst.bench_last {
        let dt = now.duration_since(prev).as_secs_f64() * 1000.0;
        hst.bench_sum_ms += dt;
        if dt < hst.bench_min_ms {
            hst.bench_min_ms = dt;
        }
        if dt > hst.bench_max_ms {
            hst.bench_max_ms = dt;
        }
        hst.bench_count = hst.bench_count.saturating_add(1);
    }
    hst.bench_last = Some(now);
    if hst.bench_count >= target {
        let n = hst.bench_count.max(1);
        let total = hst.bench_sum_ms;
        let avg = total / n as f64;
        let fps = if total > 0.0 { n as f64 * 1000.0 / total } else { 0.0 };
        let (ww, wh) = hst
            .sdl
            .as_ref()
            .map(|s| s.window_size())
            .unwrap_or((w as i32, h as i32));
        let report = format!(
            "VoXide Deluxe Windows 98 benchmark\nframes={}\nwarmup={}\ntotal_ms={:.2}\navg_ms={:.2}\nfps={:.2}\nmin_ms={:.2}\nmax_ms={:.2}\nframebuffer={}x{}\nwindow={}x{}\nrenderer=ps1-software\n",
            n,
            WARMUP,
            total,
            avg,
            fps,
            hst.bench_min_ms,
            hst.bench_max_ms,
            w,
            h,
            ww,
            wh
        );
        let path = hst.cfg.benchmark_report.clone().unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("perf.txt")))
                .unwrap_or_else(|| PathBuf::from("perf.txt"))
        });
        let _ = fs::write(&path, report.as_bytes());
        println!("{}", report);
        return true;
    }
    false
}

pub fn present_frame(rgba: &[u8], w: usize, h: usize) {
    pump_events();
    let hst = host();
    let mut argb = vec![0u32; w * h];
    for (i, px) in rgba.chunks_exact(4).enumerate() {
        if i >= argb.len() {
            break;
        }
        argb[i] = ((px[0] as u32) << 16) | ((px[1] as u32) << 8) | px[2] as u32;
    }
    if hst.ui_active {
        if let Some((gx, gy)) = hst.ui_pos {
            let gw = game_width() as f32;
            let scale = (w as f32 / gw).round().max(1.0) as i32;
            draw_ui_cursor_px(&mut argb, w, h, gx * scale as f32, gy * scale as f32, scale);
        }
    }
    hst.last_frame = argb.clone();
    hst.last_w = w;
    hst.last_h = h;
    hst.present_count += 1;
    if hst.sdl.is_some() {
        present_argb_to_sdl(hst, &argb, w, h);
    }
    if benchmark_tick(hst, w, h) {
        cleanup_and_exit(0);
    }
    if let Some(path) = hst.cfg.shot.clone() {
        if !hst.shot_written && hst.present_count >= hst.cfg.frames.max(1) {
            let _ = write_ppm(&path, w, h, &argb);
            hst.shot_written = true;
            if hst.cfg.exit_after_frames {
                cleanup_and_exit(0);
            }
        }
    }
    if hst.cfg.exit_after_frames
        && hst.cfg.shot.is_none()
        && hst.present_count >= hst.cfg.frames.max(1)
    {
        cleanup_and_exit(0);
    }
}

/// Present a PC-renderer frame from the recorded GPU command primitives.
/// Interactive runs render directly to the window-sized FBO and swap the GL
/// window; headless captures read the FBO back into the normal screenshot path.
pub fn present_pc_frame(draws: &[voxide_ps1_gpu::pc::PcDraw], vram: &[u16], display_y: u16) {
    pump_events();
    let h = host();
    h.last_display_y = display_y;
    let interactive = h.sdl.is_some();
    let (out_w, out_h) = pc_output_size(h);
    let native_w = game_width();
    let cursor = if interactive && h.ui_active {
        h.ui_pos.map(|(gx, gy)| (gx as f32, gy as f32))
    } else {
        None
    };
    let result = if let Some(gl) = h.pc_gl.as_mut() {
        gl.render_frame(
            draws,
            vram,
            out_w,
            out_h,
            native_w,
            display_y,
            cursor,
            !interactive,
        )
    } else {
        None
    };
    if interactive {
        if let Some(sdl) = h.sdl.as_ref() {
            sdl.gl_swap_window();
        }
        h.present_count += 1;
        if h.cfg.exit_after_frames
            && h.cfg.shot.is_none()
            && h.present_count >= h.cfg.frames.max(1)
        {
            cleanup_and_exit(0);
        }
        return;
    }
    let Some((mut argb, w, hh)) = result else {
        return;
    };
    if h.ui_active {
        if let Some((gx, gy)) = h.ui_pos {
            let gw = game_width() as f32;
            let scale = (w as f32 / gw).round().max(1.0) as i32;
            draw_ui_cursor_px(&mut argb, w, hh, gx * scale as f32, gy * scale as f32, scale);
        }
    }
    h.last_frame = argb.clone();
    h.last_w = w;
    h.last_h = hh;
    h.present_count += 1;
    if let Some(path) = h.cfg.shot.clone() {
        if !h.shot_written && h.present_count >= h.cfg.frames.max(1) {
            let _ = write_ppm(&path, w, hh, &argb);
            h.shot_written = true;
            if h.cfg.exit_after_frames {
                cleanup_and_exit(0);
            }
        }
    }
    if h.cfg.exit_after_frames
        && h.cfg.shot.is_none()
        && h.present_count >= h.cfg.frames.max(1)
    {
        cleanup_and_exit(0);
    }
}

/// Classic arrow pointer, scaled with the internal resolution so it matches
/// the UI pixel size and is captured in headless screenshots too.
pub(crate) fn draw_ui_cursor(argb: &mut [u32], w: usize, h: usize, gx: f32, gy: f32) {
    let scale = (w / 320).clamp(1, 4) as i32;
    let ox = (gx * w as f32 / 320.0).round() as i32;
    let oy = (gy * h as f32 / 240.0).round() as i32;
    draw_ui_cursor_px(argb, w, h, ox as f32, oy as f32, scale);
}

/// Draw the cursor at a buffer-pixel position with an explicit pixel scale.
pub(crate) fn draw_ui_cursor_px(
    argb: &mut [u32],
    w: usize,
    h: usize,
    px_in: f32,
    py_in: f32,
    scale: i32,
) {
    const ARROW: [&str; 19] = [
        "X............",
        "XX...........",
        "X#X..........",
        "X##X.........",
        "X###X........",
        "X####X.......",
        "X#####X......",
        "X######X.....",
        "X#######X....",
        "X########X...",
        "X#########X..",
        "X##########X.",
        "X#####XXXXXX.",
        "X##X##X......",
        "X#X.X##X.....",
        "XX...X##X....",
        "X.....X##X...",
        ".......XX....",
        ".............",
    ];
    let scale = scale.clamp(1, 16);
    let ox = px_in.round() as i32;
    let oy = py_in.round() as i32;
    for (row, line) in ARROW.iter().enumerate() {
        for (col, ch) in line.bytes().enumerate() {
            let color = match ch {
                b'X' => 0x0000_0000,
                b'#' => 0x00ff_ffff,
                _ => continue,
            };
            for dy in 0..scale {
                for dx in 0..scale {
                    let px = ox + col as i32 * scale + dx as i32;
                    let py = oy + row as i32 * scale + dy as i32;
                    if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                        argb[py as usize * w + px as usize] = color;
                    }
                }
            }
        }
    }
}

fn write_ppm(path: &Path, w: usize, h: usize, argb: &[u32]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut f = fs::File::create(path)?;
    write!(f, "P6\n{} {}\n255\n", w, h)?;
    let mut buf = Vec::with_capacity(w * h * 3);
    for &p in argb {
        buf.push(((p >> 16) & 255) as u8);
        buf.push(((p >> 8) & 255) as u8);
        buf.push((p & 255) as u8);
    }
    f.write_all(&buf)
}

pub fn disc_find(name: &str) -> Option<(u32, u32)> {
    host().disc.find(name)
}

pub fn disc_read_sector(lba: u32, out: &mut [u8; 2048]) -> bool {
    host().disc.read_sector(lba, out)
}

pub fn card_read_frame(frame: u16, out: &mut [u8; 128]) -> bool {
    let h = host();
    if frame >= 1024 {
        return false;
    }
    let at = frame as usize * 128;
    out.copy_from_slice(&h.card.data[at..at + 128]);
    true
}

pub fn card_write_frame(frame: u16, data: &[u8; 128]) -> bool {
    host().card.write_frame(frame, data)
}

/// Each card frame commit already wrote its 128-byte frame straight to the
/// card image; there is no whole-card rewrite to do here.
pub fn card_commit() {}

/// PC memory-card acceleration: the shared save/load job can drain a whole
/// card transaction in one guest frame instead of one card frame per VBlank
/// (the PS1 keeps its authentic paced animation and flash settle waits).
pub fn fast_card() -> bool {
    true
}

pub fn save_and_exit(code: i32) -> ! {
    cleanup_and_exit(code);
}

fn cleanup_and_exit(code: i32) -> ! {
    if let Some(h) = unsafe { (*std::ptr::addr_of_mut!(HOST)).as_mut() } {
        h.card.save();
        if !h.audio_dir.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&h.audio_dir);
        }
    }
    std::process::exit(code);
}

pub fn start_load_slot() -> Option<u8> {
    host().cfg.load_slot
}
pub fn start_new_world() -> Option<(i32, bool, bool)> {
    host().cfg.new_world
}
pub fn start_demo_cd() -> Option<usize> {
    host().cfg.demo_cd
}

pub fn disc_path_for_lba(lba: u32) -> Option<PathBuf> {
    let h = host();
    h.disc.files.iter().find_map(|f| {
        if lba >= f.lba && lba < f.lba + (f.size.max(1) + 2047) / 2048 {
            match &f.source {
                DiscSource::File(path) => Some(path.clone()),
                _ => None,
            }
        } else {
            None
        }
    })
}

/// Play a decoded PCM sample on a PS1 voice channel (0..23) through
/// SDL_mixer, caching the generated WAV by `tag`. Using the voice number as
/// the mixer channel lets a re-key replace the old sound and key-off/cutoff
/// stop it.
pub fn play_sfx_voice(voice: u8, tag: &str, rate: u32, samples: &[i16], volume: i32, loops: bool) {
    let h = host();
    let Some(mixer) = h.mixer.as_mut() else { return };
    if !mixer.ok {
        return;
    }
    let path = if let Some(p) = h.sfx_written.get(tag) {
        p.clone()
    } else {
        let safe: String = tag
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let p = h.audio_dir.join(format!("sfx-{safe}.wav"));
        if xa::write_wav(&p, rate.max(8000), samples).is_err() {
            return;
        }
        h.sfx_written.insert(tag.to_string(), p.clone());
        p
    };
    let s = path.to_string_lossy().to_string();
    mixer.play_wav_volume_on_loops(voice as i32, tag, &s, volume, loops);
}

pub fn stop_sfx_voice(voice: u8) {
    if let Some(mixer) = host().mixer.as_mut() {
        mixer.halt_channel(voice as i32);
    }
}

/// Start an XA music channel from the virtual disc (decoding to a cached WAV).
pub fn play_xa_music(path: &Path, channel: u8, looping: bool, volume_pct: i32) -> bool {
    let h = host();
    let Some(mixer) = h.mixer.as_mut() else { return true };
    if !mixer.ok {
        return true;
    }
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let key = format!("{name}:{channel}");
    let wav = if let Some(p) = h.xa_cache.get(&key) {
        p.clone()
    } else {
        let Ok((rate, pcm)) = xa::decode_channel_file(path, channel) else {
            return false;
        };
        let p = h.audio_dir.join(format!("xa-{name}-{channel}.wav"));
        if xa::write_wav(&p, rate, &pcm).is_err() {
            return false;
        }
        h.xa_cache.insert(key, p.clone());
        p
    };
    let s = wav.to_string_lossy().to_string();
    mixer.play_music_file(&s, volume_pct.clamp(0, 100), looping)
}

pub fn stop_music_audio() {
    if let Some(mutex) = unsafe { (*std::ptr::addr_of_mut!(HOST)).as_mut() } {
        if let Some(mixer) = mutex.mixer.as_mut() {
            mixer.stop_music();
        }
    }
}

pub fn set_music_audio_volume(pct: i32) {
    if let Some(hst) = unsafe { (*std::ptr::addr_of_mut!(HOST)).as_mut() } {
        if let Some(mixer) = hst.mixer.as_mut() {
            mixer.set_music_volume(pct.clamp(0, 100));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_state_writes_frames_incrementally_and_reopens_them() {
        let dir = std::env::temp_dir().join(format!(
            "voxide-card-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("card.mcd");
        let mut card = CardState::open(path.clone());
        let mut frame = [0u8; 128];
        frame[0] = 0xa5;
        frame[127] = 0x5a;
        assert!(card.write_frame(3, &frame));
        assert!(!card.dirty);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len(), 131072);
        assert_eq!(bytes[3 * 128], 0xa5);
        assert_eq!(bytes[3 * 128 + 127], 0x5a);
        // Another frame write must not disturb the previous frame.
        frame[0] = 0x3c;
        assert!(card.write_frame(9, &frame));
        let reopened = CardState::open(path);
        assert_eq!(reopened.data[3 * 128], 0xa5);
        assert_eq!(reopened.data[9 * 128], 0x3c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pc_framebuffer_width_follows_window_aspect() {
        assert_eq!(pc_native_width(5120, 1440), 853);
        assert_eq!(pc_native_width(1920, 1080), 426);
        assert_eq!(pc_native_width(1280, 720), 426);
        assert_eq!(pc_native_width(1024, 768), 320);
        assert_eq!(pc_native_width(800, 600), 320);
        // Ultra-wide beyond 11-bit command coordinates clamps safely.
        assert_eq!(pc_native_width(7680, 1080), 1023);
    }

    #[test]
    fn mouse_look_is_linear_around_center_and_signed_right() {
        let (x0, y0) = mouse_look_stick(0.0, 0.0, 8.0);
        assert_eq!((x0, y0), (128, 128));
        let (x1, y1) = mouse_look_stick(1.0, 0.0, 8.0);
        assert!(x1 > 128 && y1 == 128, "right movement: {x1},{y1}");
        let (x4, _) = mouse_look_stick(4.0, 0.0, 8.0);
        assert!(x4 > x1, "larger movement larger turn: {x1} vs {x4}");
        let (_, yd) = mouse_look_stick(0.0, 1.0, 8.0);
        let (_, yu) = mouse_look_stick(0.0, -1.0, 8.0);
        assert!(yd > 128, "mouse down is right-stick down (look down): {yd}");
        assert!(yu < 128, "mouse up is right-stick up (look up): {yu}");
        assert_eq!(256 - yd as i32, yu as i32, "symmetric vertical");
    }

    #[test]
    fn mouse_look_sensitivity_scales_the_turn() {
        let (a, _) = mouse_look_stick(3.0, 0.0, 4.0);
        let (b, _) = mouse_look_stick(3.0, 0.0, 8.0);
        assert!(b > a, "higher gain turns farther: {a} vs {b}");
    }

    #[test]
    fn direct_mouse_flick_is_not_clamped_like_a_stick() {
        let (yaw50, _) = mouse_look_delta(50.0, 0.0, 1.0);
        let (yaw500, _) = mouse_look_delta(500.0, 0.0, 1.0);
        assert!(yaw500 > yaw50 * 8, "flick must scale with distance: {yaw50} vs {yaw500}");
        let (_, down) = mouse_look_delta(0.0, 10.0, 1.0);
        assert!(down < 0, "mouse down looks down: {down}");
        let (yaw_sens, _) = mouse_look_delta(100.0, 0.0, 2.0);
        let (yaw_base, _) = mouse_look_delta(100.0, 0.0, 1.0);
        assert_eq!(yaw_sens, yaw_base * 2);
    }
}
