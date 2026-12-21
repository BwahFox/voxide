//! voxide-map-editor: a small PC map editor for VoXide Deluxe.
//!
//! The editor shows the generated world as a top-down map and lets you paint
//! blocks, raise/lower columns, revert a column to generated terrain and set
//! the player spawn. Changes are recorded as the same PS1-compatible VOXS edit
//! list the game uses, so a map saves as a normal PS1 memory-card world and
//! loads in the PS1 game (or the PC port).

use std::collections::HashSet;
use std::path::PathBuf;
use voxide_pc::card::{self, CardFile};
use voxide_pc::render::{self, Fb, TileCache};
use voxide_pc::save::{self, Outcome, WorldEntry, WorldSave};
use voxide_pc::sdl::{self, Event, Sdl};
use voxide_pc::world::World;
use voxide_pc::{
    blocks, mode, terrain, AIR, BED, BLOCK, BRICK, CACTUS, CINDERSTONE, CLAY, COBBLE, DIRT,
    EMBER_CAP, ENCHANT, FENCE, FLOWER_R, FLOWER_Y, FURNACE, GLASS, GRASS, LAVA,
    LEAVES, LUMISTONE, OBSIDIAN, PLANK, SAND, SAPLING, SIGN, SINK_SAND, SLAB, SNOW, STAIRS_N,
    STONE, SUGAR_CANE, TALL_GRASS, TNT, TORCH, VOID_STONE, WATER, WHEAT_RIPE, WOOL, WOOD,
};

const W: usize = 640;
const H: usize = 400;
const SCALE: i32 = 2;
const TOP_H: i32 = 18;
const BOT_Y: i32 = 378;
const VIEW_W: i32 = 512;
const VIEW_H: i32 = 360;
const SIDEBAR_X: i32 = 512;
const SIDEBAR_W: i32 = 128;
const ZOOMS: [i32; 8] = [2, 3, 4, 6, 8, 12, 16, 24];

const PALETTE: &[u8] = &[
    GRASS, DIRT, STONE, COBBLE, BRICK, SAND, SNOW, CLAY, PLANK, WOOD, LEAVES, GLASS, WOOL,
    OBSIDIAN, WATER, LAVA, CACTUS, TALL_GRASS, FLOWER_R, FLOWER_Y, SAPLING, WHEAT_RIPE,
    CINDERSTONE, SINK_SAND, LUMISTONE, VOID_STONE, FENCE, SLAB, STAIRS_N, voxide_pc::CRAFT_TABLE,
    voxide_pc::CHEST, FURNACE, TNT, voxide_pc::JUKEBOX, ENCHANT, SIGN, TORCH, SUGAR_CANE,
    EMBER_CAP, BED,
];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Tool {
    Paint,
    Raise,
    Lower,
    Revert,
    Spawn,
    Pick,
}

impl Tool {
    const ALL: [Tool; 6] = [
        Tool::Paint,
        Tool::Raise,
        Tool::Lower,
        Tool::Revert,
        Tool::Spawn,
        Tool::Pick,
    ];
    fn label(self) -> &'static str {
        match self {
            Tool::Paint => "PAINT",
            Tool::Raise => "RAISE",
            Tool::Lower => "LOWER",
            Tool::Revert => "REVERT",
            Tool::Spawn => "SPAWN",
            Tool::Pick => "PICK",
        }
    }
}

enum Overlay {
    None,
    Load,
    NewWorld { seed: String, flat: bool },
}

struct Options {
    card_path: PathBuf,
    load_slot: Option<u8>,
    seed: i32,
    flat: bool,
    name: [u8; save::NAME_BYTES],
    slot: Option<u8>,
    payload: Option<PathBuf>,
    shot: Option<PathBuf>,
    frames: u32,
    paints: Vec<(i32, i32, u8)>,
    save_only: bool,
}

struct Editor {
    card: CardFile,
    save: WorldSave,
    world: World,
    seed: i32,
    name: [u8; save::NAME_BYTES],
    slot: Option<u8>,
    payload_out: Option<PathBuf>,
    tool: Tool,
    block: u8,
    view_x: f32,
    view_z: f32,
    zoom: i32,
    mouse_x: i32,
    mouse_y: i32,
    mouse_left: bool,
    mouse_right: bool,
    mouse_middle: bool,
    dragging_left: bool,
    dragging_right: bool,
    last_left_cell: Option<(i32, i32)>,
    last_right_cell: Option<(i32, i32)>,
    keys: HashSet<i32>,
    overlay: Overlay,
    load_entries: Vec<WorldEntry>,
    load_sel: usize,
    message: String,
    message_t: u16,
    dirty: bool,
    quit: bool,
}

fn usage() {
    eprintln!(
        "voxide-map-editor - GUI map editor for VoXide Deluxe

USAGE:
  voxide-map-editor [options]

OPTIONS:
  --card PATH       PS1 memory card image (.mcd/.mcr) to open/save
  --load-slot N     Load world slot N (1..99) from --card
  --seed N          Seed for a new world (default 0)
  --flat            New world uses the flat world generator
  --name NAME       Save name (up to 8 ASCII characters, default MAP)
  --slot N          Save to slot N (1..99) instead of the first free slot
  --payload PATH    Also write the bare .voxs payload when saving
  --paint X,Z,BLOCK Apply a paint edit at block column X,Z before starting (repeatable)
  --save            Save the map (and exit unless --shot is also given)
  --shot OUT.ppm    Headless: render one frame to PPM and exit
  --frames N        Headless frames before writing --shot (default 2)
  -h, --help        Show this help

Controls:
  Left click        apply the selected tool (drag to paint)
  Right click       lower/erase the top block at the cursor
  Middle drag/WASD  pan the map
  Mouse wheel       zoom around the cursor
  Ctrl+S            save to the card (and --payload if set)
  Ctrl+O            load a saved world from the card
  Ctrl+N            create a new seeded world
  Esc               close overlay / quit
",
    );
}

fn parse_block(s: &str) -> Option<u8> {
    if let Ok(n) = s.parse::<u8>() {
        return Some(n);
    }
    let alias = match s.to_ascii_uppercase().replace(['_', ' '], "").as_str() {
        "LUMISTONE" => Some(LUMISTONE),
        "SINKSAND" => Some(SINK_SAND),
        "CINDERSTONE" => Some(CINDERSTONE),
        "CRAFTINGTABLE" | "CRAFTTABLE" => Some(voxide_pc::CRAFT_TABLE),
        "STAIRS" => Some(STAIRS_N),
        "EMBERCAP" => Some(EMBER_CAP),
        "SUGARCANE" => Some(SUGAR_CANE),
        "TALLGRASS" => Some(TALL_GRASS),
        "WHEATRIPE" => Some(WHEAT_RIPE),
        _ => None,
    };
    if alias.is_some() {
        return alias;
    }
    for k in 0..voxide_pc::BLOCK_KINDS as u8 {
        if blocks::block_name(k).eq_ignore_ascii_case(s) {
            return Some(k);
        }
    }
    None
}

fn parse_args() -> Options {
    let mut opts = Options {
        card_path: card::default_card_path(),
        load_slot: None,
        seed: 0,
        flat: false,
        name: *b"MAP     ",
        slot: None,
        payload: None,
        shot: None,
        frames: 2,
        paints: Vec::new(),
        save_only: false,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--card" => {
                i += 1;
                if i < args.len() {
                    opts.card_path = PathBuf::from(&args[i]);
                }
            }
            "--load-slot" => {
                i += 1;
                if i < args.len() {
                    let n: u8 = args[i].parse().unwrap_or(1);
                    opts.load_slot = Some(n.saturating_sub(1).min(98));
                }
            }
            "--seed" => {
                i += 1;
                if i < args.len() {
                    opts.seed = args[i].parse().unwrap_or(0);
                }
            }
            "--flat" => opts.flat = true,
            "--name" => {
                i += 1;
                if i < args.len() {
                    let b = args[i].as_bytes();
                    let mut n = [b' '; save::NAME_BYTES];
                    for k in 0..n.len().min(b.len()) {
                        n[k] = b[k].to_ascii_uppercase();
                    }
                    opts.name = n;
                }
            }
            "--slot" => {
                i += 1;
                if i < args.len() {
                    let n: u8 = args[i].parse().unwrap_or(1);
                    opts.slot = Some(n.saturating_sub(1).min(98));
                }
            }
            "--payload" => {
                i += 1;
                if i < args.len() {
                    opts.payload = Some(PathBuf::from(&args[i]));
                }
            }
            "--shot" => {
                i += 1;
                if i < args.len() {
                    opts.shot = Some(PathBuf::from(&args[i]));
                }
            }
            "--frames" => {
                i += 1;
                if i < args.len() {
                    opts.frames = args[i].parse().unwrap_or(2);
                }
            }
            "--paint" => {
                i += 1;
                if i < args.len() {
                    let parts: Vec<&str> = args[i].split(',').collect();
                    if parts.len() == 3 {
                        if let (Ok(x), Ok(z)) = (parts[0].parse(), parts[1].parse()) {
                            if let Some(b) = parse_block(parts[2]) {
                                opts.paints.push((x, z, b));
                            } else {
                                eprintln!("voxide-map-editor: unknown block {}", parts[2]);
                                std::process::exit(2);
                            }
                        }
                    } else {
                        eprintln!("voxide-map-editor: --paint wants X,Z,BLOCK");
                        std::process::exit(2);
                    }
                }
            }
            "--save" => opts.save_only = true,
            "-h" | "--help" | "help" => {
                usage();
                std::process::exit(0);
            }
            other => {
                eprintln!("voxide-map-editor: unknown argument {other}");
                usage();
                std::process::exit(2);
            }
        }
        i += 1;
    }
    opts
}

impl Editor {
    fn from_options(opts: Options) -> Result<Self, String> {
        let card = CardFile::open(opts.card_path.clone()).map_err(|e| e.to_string())?;
        let p = save::Player::new_at(8 * BLOCK + 32, 40 * BLOCK, 8 * BLOCK + 32);
        let save = WorldSave::new(p, 0, 8, 8);
        let world = World::new(0, 0);
        let mut ed = Self {
            card,
            save,
            world,
            seed: 0,
            name: opts.name,
            slot: opts.slot,
            payload_out: opts.payload,
            tool: Tool::Paint,
            block: GRASS,
            view_x: 0.0,
            view_z: 0.0,
            zoom: 8,
            mouse_x: 0,
            mouse_y: 0,
            mouse_left: false,
            mouse_right: false,
            mouse_middle: false,
            dragging_left: false,
            dragging_right: false,
            last_left_cell: None,
            last_right_cell: None,
            keys: HashSet::new(),
            overlay: Overlay::None,
            load_entries: Vec::new(),
            load_sel: 0,
            message: String::new(),
            message_t: 0,
            dirty: false,
            quit: false,
        };
        if let Some(slot) = opts.load_slot {
            ed.load_existing(slot)?;
        } else {
            ed.start_new(opts.seed, opts.flat);
        }
        let saved_tool = ed.tool;
        let saved_block = ed.block;
        for (x, z, b) in opts.paints {
            ed.tool = Tool::Paint;
            ed.block = b;
            ed.apply_tool_at(x, z);
        }
        ed.tool = saved_tool;
        ed.block = saved_block;
        Ok(ed)
    }

    fn set_msg(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.message_t = 180;
    }

    fn center_on(&mut self, bx: i32, bz: i32) {
        let z = self.zoom.max(1);
        self.view_x = bx as f32 - (VIEW_W / z) as f32 * 0.5;
        self.view_z = bz as f32 - (VIEW_H / z) as f32 * 0.5;
    }

    fn load_existing(&mut self, slot: u8) -> Result<(), String> {
        let ws = save::load_world(&mut self.card, slot).map_err(|e| e.to_string())?;
        mode::apply_flags(ws.flags);
        self.save = ws;
        self.seed = self.save.seed;
        self.name = self.save.name;
        self.slot = Some(slot);
        self.world.clear(self.save.seed, self.save.dim);
        let bx = voxide_pc::world_to_block_x(self.save.player.x);
        let bz = voxide_pc::world_to_block_z(self.save.player.z);
        self.center_on(bx, bz);
        self.ensure_view();
        self.dirty = false;
        self.set_msg(format!("LOADED SLOT {:02}", slot + 1));
        Ok(())
    }

    fn start_new(&mut self, seed: i32, flat: bool) {
        mode::reset();
        mode::set_flat(flat);
        self.seed = seed;
        self.world.clear(seed, 0);
        let empty = voxide_pc::edits::Edits::new();
        let (bx, bz) = terrain::pick_spawn(seed, 8, 8);
        self.world.ensure_ring_order(bx, bz, &empty, 2);
        let px = bx * BLOCK + BLOCK / 2;
        let pz = bz * BLOCK + BLOCK / 2;
        let h = self.world.surface_y(0, bx, bz);
        let mut p = save::Player::new_at(px, h * BLOCK, pz);
        p.give_starter_kit();
        let mut ws = WorldSave::new(p, seed, bx, bz);
        ws.name = self.name;
        ws.flags = mode::flags();
        self.save = ws;
        self.slot = None;
        self.center_on(bx, bz);
        self.ensure_view();
        self.dirty = false;
        self.set_msg(format!("NEW WORLD SEED {}", seed));
    }

    fn ensure_view(&mut self) {
        let z = self.zoom.max(1);
        let wx0 = self.view_x.floor() as i32;
        let wz0 = self.view_z.floor() as i32;
        let wx1 = wx0 + (VIEW_W + z - 1) / z + 2;
        let wz1 = wz0 + (VIEW_H + z - 1) / z + 2;
        let cx0 = voxide_pc::floor_div(wx0, 16);
        let cx1 = voxide_pc::floor_div(wx1, 16);
        let cz0 = voxide_pc::floor_div(wz0, 16);
        let cz1 = voxide_pc::floor_div(wz1, 16);
        let edits = &self.save.edits;
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                self.world.ensure_chunk(cx, cz, edits);
            }
        }
    }

    fn top_at(&self, x: i32, z: i32) -> Option<(i32, u8)> {
        let dim = self.world.dim;
        for y in (0..terrain::CH).rev() {
            let b = self.world.get(dim, x, y, z);
            if b != AIR {
                return Some((y, b));
            }
        }
        None
    }

    fn set_cell(&mut self, x: i32, y: i32, z: i32, b: u8) -> bool {
        if y < 0 || y >= terrain::CH {
            return false;
        }
        let dim = self.world.dim;
        let cx = voxide_pc::floor_div(x, 16);
        let cz = voxide_pc::floor_div(z, 16);
        let edits = &self.save.edits;
        self.world.ensure_chunk(cx, cz, edits);
        if !self.save.edits.record(dim, x, y, z, b) {
            self.set_msg("EDIT LIMIT REACHED");
            return false;
        }
        self.world.set(dim, x, y, z, b);
        self.dirty = true;
        true
    }

    fn clear_column(&mut self, x: i32, z: i32) -> bool {
        let dim = self.world.dim;
        let cx = voxide_pc::floor_div(x, 16);
        let cz = voxide_pc::floor_div(z, 16);
        let mut keep: Vec<(i32, i32, i32, u8)> = Vec::new();
        self.save.edits.for_chunk(dim, cx, cz, |lx, ly, lz, b| {
            let wx = cx * 16 + lx as i32;
            let wz = cz * 16 + lz as i32;
            if wx != x || wz != z {
                keep.push((wx, ly as i32, wz, b));
            }
        });
        let had = (0..terrain::CH).any(|y| self.save.edits.get(dim, x, y, z).is_some());
        if !had {
            return false;
        }
        self.save.edits.clear_chunk(dim, cx, cz);
        for (wx, y, wz, b) in keep {
            self.save.edits.record(dim, wx, y, wz, b);
        }
        self.world.chunks.remove(&(dim, cx, cz));
        let edits = &self.save.edits;
        self.world.ensure_chunk(cx, cz, edits);
        self.dirty = true;
        true
    }

    fn set_spawn(&mut self, x: i32, z: i32) {
        let top = self.top_at(x, z).map(|(y, _)| y).unwrap_or(0);
        let p = &mut self.save.player;
        p.x = x * BLOCK + BLOCK / 2;
        p.z = z * BLOCK + BLOCK / 2;
        p.y = (top + 1) * BLOCK;
        p.fall_peak = p.y;
        p.vy = 0;
        self.save.respawn_bx = x;
        self.save.respawn_bz = z;
        self.save.player.fall_peak = self.save.player.y;
        self.dirty = true;
        self.set_msg(format!("SPAWN SET {},{}", x, z));
    }

    fn apply_tool_at(&mut self, x: i32, z: i32) {
        let cx = voxide_pc::floor_div(x, 16);
        let cz = voxide_pc::floor_div(z, 16);
        let edits = &self.save.edits;
        self.world.ensure_chunk(cx, cz, edits);
        match self.tool {
            Tool::Paint => {
                let y = self.top_at(x, z).map(|(y, _)| y).unwrap_or(1);
                if !self.set_cell(x, y, z, self.block) {
                    return;
                }
            }
            Tool::Raise => {
                let y = self.top_at(x, z).map(|(y, _)| y + 1).unwrap_or(1);
                if y < terrain::CH && !self.set_cell(x, y, z, self.block) {
                    return;
                }
            }
            Tool::Lower => {
                if let Some((y, _)) = self.top_at(x, z) {
                    if !self.set_cell(x, y, z, AIR) {
                        return;
                    }
                }
            }
            Tool::Revert => {
                if !self.clear_column(x, z) {
                    return;
                }
            }
            Tool::Spawn => {
                self.set_spawn(x, z);
            }
            Tool::Pick => {
                if let Some((_, b)) = self.top_at(x, z) {
                    let k = voxide_pc::kind_of(b);
                    if k != AIR {
                        self.block = k;
                        self.set_msg(format!("PICKED {}", blocks::block_name(k)));
                    }
                }
            }
        }
    }

    fn lower_at(&mut self, x: i32, z: i32) {
        let cx = voxide_pc::floor_div(x, 16);
        let cz = voxide_pc::floor_div(z, 16);
        let edits = &self.save.edits;
        self.world.ensure_chunk(cx, cz, edits);
        if let Some((y, _)) = self.top_at(x, z) {
            self.set_cell(x, y, z, AIR);
        }
    }

    fn hover_cell(&self) -> Option<(i32, i32)> {
        if self.mouse_x < 0
            || self.mouse_x >= VIEW_W
            || self.mouse_y < TOP_H
            || self.mouse_y >= TOP_H + VIEW_H
        {
            return None;
        }
        let z = self.zoom.max(1) as f32;
        let wx = (self.view_x + self.mouse_x as f32 / z).floor() as i32;
        let wz = (self.view_z + (self.mouse_y - TOP_H) as f32 / z).floor() as i32;
        Some((wx, wz))
    }

    fn tool_rect(i: usize) -> (i32, i32, i32, i32) {
        let col = (i % 2) as i32;
        let row = (i / 2) as i32;
        (SIDEBAR_X + 4 + col * 60, 22 + row * 20, 58, 18)
    }

    fn palette_rect(i: usize) -> (i32, i32, i32, i32) {
        let col = (i % 4) as i32;
        let row = (i / 4) as i32;
        (SIDEBAR_X + 4 + col * 30, 90 + row * 28, 28, 26)
    }

    fn open_load_overlay(&mut self) {
        self.load_entries = save::worlds(&mut self.card);
        self.load_sel = self
            .slot
            .and_then(|s| self.load_entries.iter().position(|e| e.slot == s))
            .unwrap_or(0);
        self.overlay = Overlay::Load;
    }

    fn open_new_overlay(&mut self) {
        self.overlay = Overlay::NewWorld {
            seed: self.seed.to_string(),
            flat: mode::flat(),
        };
    }

    fn save_map(&mut self) {
        self.save.dim = self.world.dim;
        self.save.seed = self.world.seed;
        self.save.flags = mode::flags();
        self.save.name = self.name;
        self.save.player.hotbar_sync();
        let target = match self.slot {
            Some(s) => s,
            None => {
                let existing: Vec<u8> = self
                    .card
                    .list()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|e| save::world_slot_of(e.name()))
                    .collect();
                match (0u8..save::MAX_WORLD_SLOTS as u8).find(|s| !existing.contains(s)) {
                    Some(s) => s,
                    None => {
                        self.set_msg("MEMORY CARD FULL");
                        return;
                    }
                }
            }
        };
        let formatted = match self.card.is_formatted() {
            Ok(f) => f,
            Err(_) => {
                self.set_msg("NO MEMORY CARD");
                return;
            }
        };
        if !formatted && self.card.format().is_err() {
            self.set_msg("CARD FORMAT FAILED");
            return;
        }
        let outcome = save::save_world(&mut self.card, &mut self.save, Some(target), false);
        match outcome {
            Outcome::Saved => {
                if let Err(e) = self.card.save() {
                    self.set_msg(format!("CARD SAVE ERROR: {e}"));
                    return;
                }
                self.slot = Some(target);
                self.dirty = false;
                let mut msg = format!("SAVED SLOT {:02}", target + 1);
                if let Some(path) = self.payload_out.clone() {
                    let payload = save::serialize(&self.save);
                    if let Err(e) = std::fs::write(&path, &payload) {
                        msg = format!("SAVED CARD; PAYLOAD ERROR: {e}");
                    } else {
                        msg = format!("SAVED SLOT {:02} + PAYLOAD", target + 1);
                    }
                }
                self.set_msg(msg);
            }
            Outcome::NeedFormat => self.set_msg("BLANK CARD: SAVE AGAIN TO FORMAT"),
            Outcome::CardChanged => self.set_msg("CARD CHANGED - NOT SAVED"),
            Outcome::NoCard => self.set_msg("NO MEMORY CARD IN SLOT 1"),
            Outcome::Full => self.set_msg("MEMORY CARD FULL"),
            Outcome::Failed => self.set_msg("SAVE FAILED"),
        }
    }

    fn handle_events(&mut self, events: &[Event]) {
        for ev in events {
            match ev {
                Event::Quit => self.quit = true,
                Event::MouseMove { dx, dy, x, y } => {
                    let nx = x / SCALE;
                    let ny = y / SCALE;
                    if self.mouse_middle && matches!(self.overlay, Overlay::None) {
                        let z = self.zoom.max(1) as f32;
                        self.view_x -= (dx / SCALE) as f32 / z;
                        self.view_z -= (dy / SCALE) as f32 / z;
                    }
                    self.mouse_x = nx;
                    self.mouse_y = ny;
                    if matches!(self.overlay, Overlay::None) {
                        if self.dragging_left {
                            if let Some(cell) = self.hover_cell() {
                                if self.last_left_cell != Some(cell) {
                                    self.last_left_cell = Some(cell);
                                    self.apply_tool_at(cell.0, cell.1);
                                }
                            }
                        }
                        if self.dragging_right {
                            if let Some(cell) = self.hover_cell() {
                                if self.last_right_cell != Some(cell) {
                                    self.last_right_cell = Some(cell);
                                    self.lower_at(cell.0, cell.1);
                                }
                            }
                        }
                    }
                }
                Event::MouseButton { button, down } => {
                    match *button {
                        1 => self.mouse_left = *down,
                        2 => self.mouse_middle = *down,
                        3 => self.mouse_right = *down,
                        _ => {}
                    }
                    if !matches!(self.overlay, Overlay::None) {
                        if *down && *button == 1 {
                            self.handle_click(self.mouse_x, self.mouse_y);
                        }
                        continue;
                    }
                    if *down && *button == 1 {
                        self.handle_click(self.mouse_x, self.mouse_y);
                        if self.mouse_left && self.hover_cell().is_some() {
                            if matches!(
                                self.tool,
                                Tool::Paint | Tool::Raise | Tool::Lower | Tool::Revert | Tool::Pick
                            ) {
                                self.dragging_left = true;
                                self.last_left_cell = self.hover_cell();
                            }
                        }
                    } else if !*down && *button == 1 {
                        self.dragging_left = false;
                        self.last_left_cell = None;
                    }
                    if *down && *button == 3 {
                        if let Some(cell) = self.hover_cell() {
                            self.dragging_right = true;
                            self.last_right_cell = Some(cell);
                            self.lower_at(cell.0, cell.1);
                        }
                    } else if !*down && *button == 3 {
                        self.dragging_right = false;
                        self.last_right_cell = None;
                    }
                }
                Event::Wheel { y } => {
                    if !matches!(self.overlay, Overlay::None) {
                        continue;
                    }
                    if self.hover_cell().is_some() {
                        let idx = ZOOMS
                            .iter()
                            .position(|&z| z == self.zoom)
                            .unwrap_or(4);
                        let ni = if *y > 0 {
                            (idx + 1).min(ZOOMS.len() - 1)
                        } else {
                            idx.saturating_sub(1)
                        };
                        let new_zoom = ZOOMS[ni];
                        if new_zoom != self.zoom {
                            let old = self.zoom as f32;
                            let ax = self.view_x + self.mouse_x as f32 / old;
                            let az = self.view_z + (self.mouse_y - TOP_H) as f32 / old;
                            self.zoom = new_zoom;
                            let nz = new_zoom as f32;
                            self.view_x = ax - self.mouse_x as f32 / nz;
                            self.view_z = az - (self.mouse_y - TOP_H) as f32 / nz;
                        }
                    }
                }
                Event::Key { sc, down, ctrl, .. } => {
                    if *down {
                        self.keys.insert(*sc);
                    } else {
                        self.keys.remove(sc);
                    }
                    if !*down {
                        continue;
                    }
                    if !matches!(self.overlay, Overlay::None) {
                        self.handle_overlay_key(*sc, *ctrl);
                        continue;
                    }
                    if *ctrl && *sc == sdl::SC_S {
                        self.save_map();
                    } else if *ctrl && *sc == sdl::SC_O {
                        self.open_load_overlay();
                    } else if *ctrl && *sc == sdl::SC_N {
                        self.open_new_overlay();
                    } else if *sc == sdl::SC_ESCAPE {
                        self.quit = true;
                    }
                }
                Event::Text(c) => {
                    if let Overlay::NewWorld { seed, .. } = &mut self.overlay {
                        if (*c == '-' && seed.is_empty()) || c.is_ascii_digit() {
                            if seed.len() < 11 {
                                seed.push(*c);
                            }
                        }
                    }
                }
            }
        }
    }

    fn handle_click(&mut self, mx: i32, my: i32) {
        if matches!(self.overlay, Overlay::None) {
            for (i, t) in Tool::ALL.iter().enumerate() {
                let (x, y, w, h) = Self::tool_rect(i);
                if mx >= x && mx < x + w && my >= y && my < y + h {
                    self.tool = *t;
                    self.set_msg(format!("TOOL {}", t.label()));
                    return;
                }
            }
            for (i, &b) in PALETTE.iter().enumerate() {
                let (x, y, w, h) = Self::palette_rect(i);
                if mx >= x && mx < x + w && my >= y && my < y + h {
                    self.block = b;
                    self.set_msg(format!("BLOCK {}", blocks::block_name(b)));
                    return;
                }
            }
            if let Some(cell) = self.hover_cell() {
                self.apply_tool_at(cell.0, cell.1);
                self.last_left_cell = Some(cell);
                if matches!(self.tool, Tool::Spawn | Tool::Pick) {
                    self.dragging_left = false;
                } else {
                    self.dragging_left = true;
                }
            }
        }
    }

    fn handle_overlay_key(&mut self, sc: i32, _ctrl: bool) {
        match &mut self.overlay {
            Overlay::None => {}
            Overlay::Load => match sc {
                sdl::SC_ESCAPE => self.overlay = Overlay::None,
                sdl::SC_UP | sdl::SC_W => {
                    if !self.load_entries.is_empty() {
                        self.load_sel = (self.load_sel + self.load_entries.len() - 1)
                            % self.load_entries.len();
                    }
                }
                sdl::SC_DOWN | sdl::SC_S => {
                    if !self.load_entries.is_empty() {
                        self.load_sel = (self.load_sel + 1) % self.load_entries.len();
                    }
                }
                sdl::SC_RETURN | sdl::SC_SPACE => {
                    if let Some(e) = self.load_entries.get(self.load_sel).cloned() {
                        if e.summary.is_some() {
                            self.overlay = Overlay::None;
                            if let Err(err) = self.load_existing(e.slot) {
                                self.set_msg(format!("LOAD ERROR: {err}"));
                            }
                        } else {
                            self.set_msg("SAVE CANNOT BE READ");
                        }
                    }
                }
                _ => {}
            },
            Overlay::NewWorld { seed, flat } => match sc {
                sdl::SC_ESCAPE => self.overlay = Overlay::None,
                sdl::SC_BACKSPACE => {
                    seed.pop();
                }
                sdl::SC_SPACE => {
                    *flat = !*flat;
                }
                sdl::SC_RETURN => {
                    let s = if seed.is_empty() { 0 } else { seed.parse().unwrap_or(0) };
                    let f = *flat;
                    self.overlay = Overlay::None;
                    self.slot = None;
                    self.start_new(s, f);
                }
                _ => {}
            },
        }
    }

    fn update(&mut self, dt: f32) {
        if self.message_t > 0 {
            self.message_t -= 1;
            if self.message_t == 0 {
                self.message.clear();
            }
        }
        if matches!(self.overlay, Overlay::None) {
            let mut dx = 0.0f32;
            let mut dz = 0.0f32;
            let z = self.zoom.max(1) as f32;
            let speed = 220.0 / z;
            if self.keys.contains(&sdl::SC_A) || self.keys.contains(&sdl::SC_LEFT) {
                dx -= 1.0;
            }
            if self.keys.contains(&sdl::SC_D) || self.keys.contains(&sdl::SC_RIGHT) {
                dx += 1.0;
            }
            if self.keys.contains(&sdl::SC_W) || self.keys.contains(&sdl::SC_UP) {
                dz -= 1.0;
            }
            if self.keys.contains(&sdl::SC_S) || self.keys.contains(&sdl::SC_DOWN) {
                dz += 1.0;
            }
            self.view_x += dx * speed * dt;
            self.view_z += dz * speed * dt;
        }
        self.ensure_view();
    }

    fn draw_map(&mut self, fb: &mut Fb, cache: &TileCache) {
        fb.fill_rect(0, TOP_H, VIEW_W, VIEW_H, render::rgb(12, 16, 22));
        let z = self.zoom.max(1);
        let zf = z as f32;
        let wx0 = (self.view_x - 1.0).floor() as i32;
        let wz0 = (self.view_z - 1.0).floor() as i32;
        let cols = (VIEW_W as f32 / zf).ceil() as i32 + 3;
        let rows = (VIEW_H as f32 / zf).ceil() as i32 + 3;
        let dim = self.world.dim;
        for dz in 0..rows {
            let wz = wz0 + dz;
            let sy0 = (((wz as f32 - self.view_z) * zf).round() as i32) + TOP_H;
            let sy1 = (((wz as f32 + 1.0 - self.view_z) * zf).round() as i32) + TOP_H;
            if sy1 <= TOP_H || sy0 >= TOP_H + VIEW_H {
                continue;
            }
            for dx in 0..cols {
                let wx = wx0 + dx;
                let sx0 = (((wx as f32 - self.view_x) * zf).round() as i32) + 0;
                let sx1 = (((wx as f32 + 1.0 - self.view_x) * zf).round() as i32) + 0;
                if sx1 <= 0 || sx0 >= VIEW_W {
                    continue;
                }
                let top = self.top_at(wx, wz);
                let cxa = sx0.max(0);
                let cxb = sx1.min(VIEW_W);
                let cya = sy0.max(TOP_H);
                let cyb = sy1.min(TOP_H + VIEW_H);
                if cxa >= cxb || cya >= cyb {
                    continue;
                }
                let cw = (sx1 - sx0).max(1);
                let ch = (sy1 - sy0).max(1);
                let (tile, shade) = match top {
                    Some((y, b)) => {
                        let k = voxide_pc::kind_of(b);
                        let t = if k == AIR {
                            None
                        } else {
                            Some(blocks::face_tile(b, 2))
                        };
                        let sh = 0.72 + 0.28 * ((y as f32) / 54.0).clamp(0.0, 1.0);
                        (t, sh)
                    }
                    None => (None, 0.0),
                };
                if let Some(tile) = tile {
                    let ti = (tile as usize).min(cache.px.len() - 1);
                    let tile_px = &cache.px[ti];
                    let tile_a = &cache.alpha[ti];
                    let flat = cache.flat[ti];
                    let scale = (shade * 256.0) as u32;
                    for py in cya..cyb {
                        let ry = py - sy0;
                        let ty = ((ry * 16) / ch).clamp(0, 15) as usize;
                        let row = py as usize * fb.w;
                        for px in cxa..cxb {
                            let rx = px - sx0;
                            let tx = ((rx * 16) / cw).clamp(0, 15) as usize;
                            let ti2 = ty * 16 + tx;
                            let s = if tile_a[ti2] { tile_px[ti2] } else { flat };
                            let r = (render::red(s) as u32 * scale >> 8) as u8;
                            let g = (render::green(s) as u32 * scale >> 8) as u8;
                            let b = (render::blue(s) as u32 * scale >> 8) as u8;
                            fb.px[row + px as usize] = render::rgb(r, g, b);
                        }
                    }
                    let _ = dim;
                } else {
                    for py in cya..cyb {
                        let row = py as usize * fb.w;
                        for px in cxa..cxb {
                            fb.px[row + px as usize] = render::rgb(24, 34, 48);
                        }
                    }
                }
            }
        }
        // Spawn marker.
        let pbx = voxide_pc::world_to_block_x(self.save.player.x);
        let pbz = voxide_pc::world_to_block_z(self.save.player.z);
        if let Some((sx, sy, cw, ch)) = self.cell_rect(pbx, pbz) {
            let c = render::rgb(80, 230, 255);
            fb.outline(sx, sy, cw.max(1), ch.max(1), c);
            fb.outline(sx - 1, sy - 1, cw.max(1) + 2, ch.max(1) + 2, c);
        }
        // Hover outline.
        if let Some((wx, wz)) = self.hover_cell() {
            if let Some((sx, sy, cw, ch)) = self.cell_rect(wx, wz) {
                let c = render::rgb(255, 255, 230);
                fb.outline(sx, sy, cw.max(1), ch.max(1), c);
            }
        }
    }

    fn cell_rect(&self, wx: i32, wz: i32) -> Option<(i32, i32, i32, i32)> {
        let zf = self.zoom.max(1) as f32;
        let sx0 = ((wx as f32 - self.view_x) * zf).round() as i32;
        let sx1 = ((wx as f32 + 1.0 - self.view_x) * zf).round() as i32;
        let sy0 = ((wz as f32 - self.view_z) * zf).round() as i32 + TOP_H;
        let sy1 = ((wz as f32 + 1.0 - self.view_z) * zf).round() as i32 + TOP_H;
        if sx1 <= 0 || sx0 >= VIEW_W || sy1 <= TOP_H || sy0 >= TOP_H + VIEW_H {
            return None;
        }
        Some((
            sx0.max(0),
            sy0.max(TOP_H),
            (sx1 - sx0).max(1).min(VIEW_W),
            (sy1 - sy0).max(1).min(VIEW_H),
        ))
    }

    fn draw(&mut self, fb: &mut Fb, cache: &TileCache) {
        fb.fill_rect(0, 0, W as i32, H as i32, render::rgb(16, 20, 28));
        self.draw_map(fb, cache);
        // Sidebar.
        fb.fill_rect(SIDEBAR_X, TOP_H, SIDEBAR_W, H as i32 - TOP_H, render::rgb(24, 28, 38));
        fb.fill_rect(SIDEBAR_X, TOP_H, 1, H as i32 - TOP_H, render::rgb(52, 58, 74));
        for (i, t) in Tool::ALL.iter().enumerate() {
            let (x, y, w, h) = Self::tool_rect(i);
            let sel = *t == self.tool;
            fb.fill_rect(x, y, w, h, if sel { render::rgb(70, 90, 140) } else { render::rgb(40, 46, 60) });
            fb.outline(x, y, w, h, if sel { render::rgb(255, 240, 150) } else { render::rgb(16, 20, 28) });
            fb.text_plain(x + 9, y + 5, t.label(), (240, 240, 240), 1);
        }
        fb.text_plain(SIDEBAR_X + 6, 80, "BLOCKS", (150, 160, 180), 1);
        for (i, &b) in PALETTE.iter().enumerate() {
            if i >= 40 {
                break;
            }
            let (x, y, w, h) = Self::palette_rect(i);
            let sel = b == self.block;
            fb.fill_rect(x, y, w, h, if sel { render::rgb(70, 90, 140) } else { render::rgb(34, 40, 52) });
            if sel {
                fb.outline(x, y, w, h, render::rgb(255, 240, 150));
            }
            fb.draw_tile(cache, blocks::icon_tile(b), x + 6, y + 5, 1, (255, 255, 255));
        }
        // Top bar.
        fb.fill_rect(0, 0, W as i32, TOP_H, render::rgb(18, 22, 32));
        fb.fill_rect(0, TOP_H - 1, W as i32, 1, render::rgb(52, 58, 74));
        let slot_s = match self.slot {
            Some(s) => format!("{:02}", s + 1),
            None => "NEW".to_string(),
        };
        let top = format!(
            "VOXIDE MAP EDITOR  SEED {}  EDITS {}/{}  SLOT {}  ZOOM {}",
            self.seed,
            self.save.edits.len(),
            voxide_pc::edits::CAP,
            slot_s,
            self.zoom
        );
        fb.text_plain(4, 5, &top, (225, 230, 240), 1);
        // Bottom bars.
        fb.fill_rect(0, BOT_Y, W as i32, H as i32 - BOT_Y, render::rgb(18, 22, 32));
        fb.fill_rect(0, BOT_Y, W as i32, 1, render::rgb(52, 58, 74));
        fb.text_plain(
            4,
            BOT_Y + 2,
            "LMB:TOOL RMB:LOWER MMB/WASD:PAN WHEEL:ZOOM CTRL+S:SAVE CTRL+O:LOAD CTRL+N:NEW",
            (170, 180, 200),
            1,
        );
        let info = if !self.message.is_empty() {
            self.message.clone()
        } else {
            let cursor = match self.hover_cell() {
                Some((x, z)) => match self.top_at(x, z) {
                    Some((y, b)) => format!("{},{} Y {} {}", x, z, y, blocks::block_name(b)),
                    None => format!("{},{} EMPTY", x, z),
                },
                None => "-".to_string(),
            };
            format!(
                "TOOL {}  BLOCK {}  CURSOR {}",
                self.tool.label(),
                blocks::block_name(self.block),
                cursor
            )
        };
        let info: String = info.chars().take(79).collect();
        fb.text_plain(4, BOT_Y + 11, &info, (240, 230, 160), 1);
        // Overlays.
        match &self.overlay {
            Overlay::None => {}
            Overlay::Load => {
                fb.blend_rect(0, 0, W as i32, H as i32, render::rgb(0, 0, 0), 0.65);
                let px = 150;
                let py = 70;
                let pw = 340;
                let ph = 260;
                fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
                fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
                fb.text_centered(py + 10, "LOAD WORLD", (0x20, 0x20, 0x30), 2);
                if self.load_entries.is_empty() {
                    fb.text_centered(py + 115, "NO SAVES ON THIS CARD", (0x50, 0x20, 0x20), 1);
                } else {
                    for (i, e) in self.load_entries.iter().enumerate().take(10) {
                        let y = py + 40 + i as i32 * 16;
                        let sel = i == self.load_sel;
                        if sel {
                            fb.fill_rect(px + 12, y - 2, pw - 24, 14, render::rgb(0x55, 0x66, 0x99));
                        }
                        let c = if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) };
                        let name = save::clean_name_str(&e.name);
                        let line = match e.summary {
                            Some(s) => format!("{:02}  {:10}  EDITS {}", e.slot + 1, name, s.edits),
                            None => format!("{:02}  {:10}  UNREADABLE", e.slot + 1, name),
                        };
                        fb.text_plain(px + 18, y, &line, c, 1);
                    }
                }
                fb.text_centered(py + ph - 22, "W/S: SELECT   ENTER: LOAD   ESC: CANCEL", (0x28, 0x28, 0x30), 1);
            }
            Overlay::NewWorld { seed, flat } => {
                fb.blend_rect(0, 0, W as i32, H as i32, render::rgb(0, 0, 0), 0.65);
                let px = 160;
                let py = 120;
                let pw = 320;
                let ph = 150;
                fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
                fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
                fb.text_centered(py + 10, "NEW WORLD", (0x20, 0x20, 0x30), 2);
                fb.text_plain(px + 18, py + 48, &format!("SEED: {}_", seed), (0x20, 0x20, 0x30), 1);
                fb.text_plain(
                    px + 18,
                    py + 68,
                    &format!("WORLD TYPE: {}", if *flat { "FLAT" } else { "NORMAL" }),
                    (0x20, 0x20, 0x30),
                    1,
                );
                fb.text_plain(px + 18, py + 100, "TYPE SEED (DIGITS/-)", (0x40, 0x40, 0x50), 1);
                fb.text_plain(px + 18, py + 114, "SPACE: FLAT/NORMAL", (0x40, 0x40, 0x50), 1);
                fb.text_plain(px + 18, py + 128, "ENTER: CREATE   ESC: CANCEL", (0x28, 0x28, 0x30), 1);
            }
        }
    }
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

fn main() {
    let opts = parse_args();
    let shot = opts.shot.clone();
    let frames = opts.frames.max(1);
    let save_only = opts.save_only;
    let mut ed = match Editor::from_options(opts) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("voxide-map-editor: {e}");
            std::process::exit(1);
        }
    };
    if save_only {
        ed.save_map();
        println!("{}", ed.message);
        if shot.is_none() {
            if ed.message.contains("SAVED") {
                return;
            }
            std::process::exit(1);
        }
    }
    let mut fb = Fb::new_sized(W, H);
    let cache = TileCache::new();
    if shot.is_some() {
        std::env::set_var("SDL_VIDEODRIVER", "dummy");
        std::env::set_var("SDL_AUDIODRIVER", "dummy");
    }
    let mut sdl = match Sdl::new_scaled(
        "VoXide Map Editor",
        W,
        H,
        shot.is_some(),
        SCALE as usize,
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("voxide-map-editor: {e}");
            std::process::exit(1);
        }
    };
    let mut last = std::time::Instant::now();
    let mut frame_no = 0u32;
    while !ed.quit {
        let events = sdl.poll_events();
        ed.handle_events(&events);
        if ed.quit {
            break;
        }
        let now = std::time::Instant::now();
        let dt = if shot.is_some() {
            1.0 / 60.0
        } else {
            (now - last).as_secs_f32().min(0.1)
        };
        last = now;
        ed.update(dt);
        ed.draw(&mut fb, &cache);
        sdl.present(&fb.px);
        frame_no += 1;
        if let Some(path) = &shot {
            if frame_no >= frames {
                if let Err(e) = write_ppm(path, W, H, &fb.px) {
                    eprintln!("voxide-map-editor: {e}");
                    std::process::exit(1);
                }
                println!("voxide-map-editor: wrote {}", path.display());
                break;
            }
        }
        if shot.is_none() {
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    }
}
