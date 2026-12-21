//! Sound effects: plays the same CC0 recordings shipped in assets/sfx/*.wav
//! through SDL2_mixer. Missing files simply leave the port silent.

use crate::sdl::Mixer;
use std::path::PathBuf;

const NAMES: [&str; 27] = [
    "step_grass",
    "step_stone",
    "step_sand",
    "step_wood",
    "dig_soft",
    "dig_stone",
    "dig_wood",
    "break",
    "place",
    "hurt",
    "door",
    "chest",
    "click",
    "confirm",
    "pig",
    "cow",
    "sheep",
    "chicken",
    "zombie",
    "bones",
    "bark",
    "hiss",
    "splash",
    "eat",
    "explode",
    "bow",
    "arrow_hit",
];

pub struct Audio {
    pub mixer: Mixer,
    pub dir: Option<PathBuf>,
}

impl Audio {
    pub fn new() -> Self {
        let dir = find_assets();
        Self {
            mixer: Mixer::new(),
            dir,
        }
    }
    pub fn play(&mut self, idx: usize) {
        if idx >= NAMES.len() {
            return;
        }
        let Some(dir) = &self.dir else {
            return;
        };
        let path = dir.join(format!("{}.wav", NAMES[idx]));
        if !path.exists() {
            return;
        }
        let s = path.to_string_lossy().to_string();
        self.mixer.play_wav(NAMES[idx], &s);
    }
    pub fn step(&mut self, block: u8) -> usize {
        use crate::*;
        match kind_of(block) {
            SAND | crate::SINK_SAND | crate::CLAY | crate::SNOW => 2,
            STONE | COBBLE | crate::BRICK | crate::OBSIDIAN | COAL_ORE | IRON_ORE | GOLD_ORE
            | DIAMOND_ORE | crate::CINDERSTONE | VOID_STONE => 1,
            WOOD | PLANK | crate::CRAFT_TABLE | crate::CHEST | crate::FENCE | crate::LADDER
            | crate::JUKEBOX | crate::SIGN => 3,
            _ => 0,
        }
    }
    pub fn dig(&mut self, block: u8) -> usize {
        use crate::*;
        match kind_of(block) {
            SAND | DIRT | GRASS | crate::CLAY | crate::SINK_SAND | crate::SNOW => 4,
            WOOD | PLANK | crate::CRAFT_TABLE | crate::CHEST | crate::FENCE | crate::LADDER
            | crate::JUKEBOX | crate::SIGN => 6,
            _ => 5,
        }
    }
    pub fn break_snd(&self) -> usize {
        7
    }
    pub fn place_snd(&self) -> usize {
        8
    }
    pub fn click(&self) -> usize {
        12
    }
    pub fn confirm(&self) -> usize {
        13
    }
    pub fn music_play(&mut self, path: &str, volume_pct: i32, loops: bool) -> bool {
        self.mixer.play_music_file(path, volume_pct, loops)
    }
    pub fn music_stop(&mut self) {
        self.mixer.stop_music();
    }
    pub fn music_playing(&self) -> bool {
        self.mixer.music_playing()
    }
    pub fn set_music_volume(&mut self, pct: i32) {
        self.mixer.set_music_volume(pct);
    }
}

pub fn find_assets_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("VOXIDE_ASSETS") {
        let d = PathBuf::from(p);
        if d.exists() {
            return Some(d);
        }
    }
    let cwd = std::env::current_dir().ok()?;
    let mut cur: Option<&std::path::Path> = Some(cwd.as_path());
    while let Some(p) = cur {
        for cand in [p.join("assets"), p.join("..").join("assets")] {
            if cand.exists() {
                return Some(cand);
            }
        }
        cur = p.parent();
    }
    None
}

fn find_assets() -> Option<PathBuf> {
    let d = find_assets_dir()?.join("sfx");
    if d.exists() {
        Some(d)
    } else {
        None
    }
}
