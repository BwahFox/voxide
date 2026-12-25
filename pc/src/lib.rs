#![allow(static_mut_refs)]

// Shared PS1 modules import `psx_fx::rng::LcgRng`; alias this crate to provide
// the tiny host copy defined in `rng.rs`.
extern crate self as psx_fx;

/// Minimal host PRNG matching `psx_fx::rng`.
pub mod rng;

/// Shared block-state palette from the PS1 tree.
pub mod bstate {
    include!(concat!(env!("OUT_DIR"), "/bstate.rs"));
}
/// Per-world mode flags (creative/flat/peaceful) shared with PS1 saves.
pub mod mode {
    include!(concat!(env!("OUT_DIR"), "/mode.rs"));
}
/// Slot inventory model shared with the PS1 build.
pub mod inventory {
    include!(concat!(env!("OUT_DIR"), "/inventory.rs"));
}
/// Frozen UI layout revision format shared with the PS1 build.
pub mod layoutfile {
    include!(concat!(env!("OUT_DIR"), "/layoutfile.rs"));
}
/// Purring Cat Studios boot intro logo texture data shared with PS1.
pub mod introdata {
    include!(concat!(env!("OUT_DIR"), "/introdata.rs"));
}
/// The PS1 edit store (per-chunk, 4,096 edits, packed card format).
pub mod edits {
    include!(concat!(env!("OUT_DIR"), "/edits.rs"));
}
/// Block shapes shared with the PS1 version.
pub mod shape {
    include!(concat!(env!("OUT_DIR"), "/shape.rs"));
}
/// Texture atlas definitions and palettes shared with the PS1 version.
pub mod texdata {
    include!(concat!(env!("OUT_DIR"), "/texdata.rs"));
}
pub mod tex {
    include!(concat!(env!("OUT_DIR"), "/tex.rs"));
}
/// Simulation clock units shared with the PS1 version.
pub mod units {
    include!(concat!(env!("OUT_DIR"), "/units.rs"));
}
/// Music scheduling rules/data shared with the PS1 version.
pub mod music_plan {
    include!(concat!(env!("OUT_DIR"), "/music_plan.rs"));
}
pub mod musicdata {
    include!(concat!(env!("OUT_DIR"), "/musicdata.rs"));
}

/// Memory-card save icon built from the shared grass block side texture.
pub mod card_icon {
    include!(concat!(env!("OUT_DIR"), "/card_icon.rs"));
}
/// VXDM v2 demo format and semantic input codec shared with the PS1 build.
pub mod demo {
    include!(concat!(env!("OUT_DIR"), "/demo.rs"));
}

pub mod audio;
pub mod blast {
    include!(concat!(env!("OUT_DIR"), "/blast.rs"));
}
pub mod blocks;
pub mod bow {
    include!(concat!(env!("OUT_DIR"), "/bow.rs"));
}
pub mod card;
pub mod flame {
    include!(concat!(env!("OUT_DIR"), "/flame.rs"));
}
pub mod font;
pub mod demo_run;
pub mod game;
pub mod intro;
pub mod layout;
pub mod mob {
    include!(concat!(env!("OUT_DIR"), "/mob.rs"));
}
pub mod music;
pub mod recipes;
pub mod redstone {
    include!(concat!(env!("OUT_DIR"), "/redstone.rs"));
}
pub mod render;
pub mod save;
pub mod sim;
pub mod sdl;
pub mod shim;
pub mod signs;
pub mod sleep {
    include!(concat!(env!("OUT_DIR"), "/sleep.rs"));
}
pub mod terrain;
pub mod tnt;
pub mod vehicle;
pub mod weather;
pub mod world;
pub mod xa;

pub use shim::*;

// ---------------------------------------------------------------------------
// Block and item kinds, kept in lock-step with game/src/main.rs.
// ---------------------------------------------------------------------------
pub const AIR: u8 = 0;
pub const GRASS: u8 = 1;
pub const DIRT: u8 = 2;
pub const STONE: u8 = 3;
pub const WOOD: u8 = 4;
pub const LEAVES: u8 = 5;
pub const SAND: u8 = 6;
pub const WATER: u8 = 7;
pub const COAL_ORE: u8 = 8;
pub const IRON_ORE: u8 = 9;
pub const GOLD_ORE: u8 = 10;
pub const DIAMOND_ORE: u8 = 11;
pub const LAVA: u8 = 12;
pub const SNOW: u8 = 13;
pub const GLASS: u8 = 14;
pub const CHEST: u8 = 15;
pub const PLANK: u8 = 16;
pub const STICK: u8 = 17;
pub const FURNACE: u8 = 18;
pub const IRON_INGOT: u8 = 19;
pub const BED: u8 = 20;
pub const WIRE: u8 = 21;
pub const TORCH: u8 = 22;
pub const PISTON: u8 = 23;
pub const TNT: u8 = 24;
pub const WHEAT: u8 = 25;
pub const WHEAT_RIPE: u8 = 26;
pub const SEEDS: u8 = 27;
pub const WHEAT_ITEM: u8 = 28;
pub const BREAD: u8 = 29;
pub const BOW: u8 = 30;
pub const ARROW: u8 = 31;
pub const WOOL: u8 = 32;
pub const LADDER: u8 = 33;
pub const BUCKET: u8 = 34;
pub const WATER_BUCKET: u8 = 35;
pub const LAVA_BUCKET: u8 = 36;
pub const BONE: u8 = 37;
pub const BONEMEAL: u8 = 38;
pub const FISHING_ROD: u8 = 39;
pub const COBBLE: u8 = 40;
pub const ENCHANT: u8 = 41;
pub const SAPLING: u8 = 42;
pub const RAW_MEAT: u8 = 43;
pub const COOKED_MEAT: u8 = 44;
pub const RAW_FISH: u8 = 122;
pub const BOAT: u8 = 123;
pub const MINECART: u8 = 124;
pub const RAIL: u8 = 125;
pub const GUNPOWDER: u8 = 45;
pub const DOOR_C: u8 = 46;
pub const DOOR_O: u8 = 47;
pub const CACTUS: u8 = 48;
pub const CLAY: u8 = 49;
pub const BRICK: u8 = 50;
pub const FLOWER_R: u8 = 51;
pub const FLOWER_Y: u8 = 52;
pub const TALL_GRASS: u8 = 53;
pub const WATER_F1: u8 = 54;
pub const WATER_F7: u8 = 60;
pub const SLAB: u8 = 61;
pub const FENCE: u8 = 62;
pub const STAIRS_N: u8 = 63;
pub const STAIRS_E: u8 = 64;
pub const STAIRS_S: u8 = 65;
pub const STAIRS_W: u8 = 66;
pub const FIRE: u8 = 70;
pub const OBSIDIAN: u8 = 71;
pub const CINDERSTONE: u8 = 72;
pub const SINK_SAND: u8 = 73;
pub const LUMISTONE: u8 = 74;
pub const PORTAL: u8 = 75;
pub const FLINT_STEEL: u8 = 76;
pub const EMBER_CAP: u8 = 77;
pub const BOTTLE: u8 = 78;
pub const POTION_AWKWARD: u8 = 79;
pub const POTION_SPEED: u8 = 80;
pub const POTION_STRENGTH: u8 = 81;
pub const POTION_REGEN: u8 = 82;
pub const POTION_FIRE: u8 = 83;
pub const VOID_STONE: u8 = 84;
pub const VOID_PORTAL: u8 = 85;
pub const VOID_EYE: u8 = 86;
pub const STRING: u8 = 87;
pub const SUGAR_CANE: u8 = 88;
pub const VOID_PEARL: u8 = 89;
pub const EMBER_ROD: u8 = 90;
pub const WAILER_TEAR: u8 = 91;
pub const MAGMA_PASTE: u8 = 92;
pub const CRAFT_TABLE: u8 = 93;
pub const ARMOR0: u8 = 94;
pub const ARMOR_KINDS: u8 = 8;
pub const LAVA_F1: u8 = 98;
pub const LAVA_F3: u8 = 100;
pub const RSTORCH: u8 = 102;
pub const LEVER: u8 = 103;
pub const PISTON_HEAD: u8 = 104;
pub const JUKEBOX: u8 = 105;
pub const SIGN: u8 = 106;
/// Colored wool blocks; white is WOOL (32), these use extra wool texture rows.
pub const ORANGE_WOOL: u8 = 107;
pub const MAGENTA_WOOL: u8 = 108;
pub const LIGHT_BLUE_WOOL: u8 = 109;
pub const YELLOW_WOOL: u8 = 110;
pub const LIME_WOOL: u8 = 111;
pub const PINK_WOOL: u8 = 112;
pub const GRAY_WOOL: u8 = 113;
pub const LIGHT_GRAY_WOOL: u8 = 114;
pub const CYAN_WOOL: u8 = 115;
pub const PURPLE_WOOL: u8 = 116;
pub const BLUE_WOOL: u8 = 117;
pub const BROWN_WOOL: u8 = 118;
pub const GREEN_WOOL: u8 = 119;
pub const RED_WOOL: u8 = 120;
pub const BLACK_WOOL: u8 = 121;

pub const BLOCK_KINDS: usize = 128;
pub const BLOCK: i32 = 64;
pub const DIRS: [(i32, i32, i32); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, 1, 0),
    (0, -1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

// Tool classes (same values as the PS1 game).
pub const TOOL_NONE: u8 = 0;
pub const TOOL_PICK: u8 = 1;
pub const TOOL_AXE: u8 = 2;
pub const TOOL_SHOVEL: u8 = 3;
pub const TOOL_SWORD: u8 = 4;

// Recipe output sentinels shared with the save/crafting code.
pub const CRAFT_PICK: u8 = 255;
pub const CRAFT_AXE: u8 = 253;
pub const CRAFT_SHOVEL: u8 = 252;
pub const CRAFT_SWORD: u8 = 251;
pub const CRAFT_HELMET: u8 = 247;
pub const CRAFT_CHEST: u8 = 248;
pub const CRAFT_LEGS: u8 = 249;
pub const CRAFT_BOOTS: u8 = 250;

pub const WATER_MAX_RUN: u8 = 7;
pub const LAVA_MAX_RUN: u8 = 3;

pub const MAX_HEALTH: i32 = 20;
pub const MAX_FOOD: i32 = 20;
pub const MAX_CHESTS: usize = 16;
pub const MAX_FURNACES: usize = 8;
pub const TAMED_CAP: usize = 4;
pub const HOTBAR_VIS: usize = 9;
pub const EYE_HEIGHT: i32 = 104;
pub const PLAYER_HALF_W: i32 = 19;
pub const PLAYER_HEIGHT: i32 = 115;
pub const DAY_LEN: u32 = units::java_ticks(24_000) as u32;

pub const ARMOR_POINTS: [[i32; 4]; 2] = [[2, 6, 5, 2], [3, 8, 6, 3]];
pub const ARMOR_TOUGH: [i32; 2] = [0, 2];
pub const ARMOR_DUR: [[u16; 4]; 2] = [[165, 240, 225, 195], [363, 528, 495, 429]];
pub const TOOL_DUR: [u16; 5] = [0, 59, 131, 250, 1561];
pub const ITEM_DUR: [(u8, u16); 3] = [(BOW, 384), (FISHING_ROD, 64), (FLINT_STEEL, 64)];

/// Same rule as the PS1 game (bstate): a cell's kind without its state.
#[inline(always)]
pub fn kind_of(b: u8) -> u8 {
    bstate::kind_of(b)
}

#[inline]
pub fn floor_div(v: i32, d: i32) -> i32 {
    if v >= 0 {
        v / d
    } else {
        -((-v + d - 1) / d)
    }
}

#[inline]
pub fn is_water(b: u8) -> bool {
    b == WATER || (b >= WATER_F1 && b <= WATER_F7)
}

#[inline]
pub fn water_level(b: u8) -> u8 {
    if b == WATER {
        0
    } else if b >= WATER_F1 && b <= WATER_F7 {
        b - WATER_F1 + 1
    } else {
        WATER_MAX_RUN + 1
    }
}

#[inline]
pub fn water_of_level(level: u8) -> u8 {
    WATER_F1 + level - 1
}

#[inline]
pub fn is_lava(b: u8) -> bool {
    b == LAVA || (b >= LAVA_F1 && b <= LAVA_F3)
}

#[inline]
pub fn lava_level(b: u8) -> u8 {
    if b == LAVA {
        0
    } else if b >= LAVA_F1 && b <= LAVA_F3 {
        b - LAVA_F1 + 1
    } else {
        LAVA_MAX_RUN + 1
    }
}

#[inline]
pub fn lava_of_level(level: u8) -> u8 {
    LAVA_F1 + level - 1
}

#[inline]
pub fn is_flowing_water(b: u8) -> bool {
    b >= WATER_F1 && b <= WATER_F7
}

#[inline]
pub fn is_flowing_lava(b: u8) -> bool {
    b >= LAVA_F1 && b <= LAVA_F3
}

pub fn armor_piece(item: u8) -> Option<(usize, usize)> {
    if item >= ARMOR0 && item < ARMOR0 + ARMOR_KINDS {
        let k = (item - ARMOR0) as usize;
        Some((k / 4, k % 4))
    } else {
        None
    }
}

pub fn armor_item(tier: usize, slot: usize) -> u8 {
    ARMOR0 + (tier * 4 + slot) as u8
}

#[inline]
pub fn is_stairs(b: u8) -> bool {
    b >= STAIRS_N && b <= STAIRS_W
}

#[inline]
pub fn block_to_world_x(x: i32) -> i32 {
    x * BLOCK
}
#[inline]
pub fn block_to_world_z(z: i32) -> i32 {
    z * BLOCK
}
#[inline]
pub fn world_to_block_x(x: i32) -> i32 {
    floor_div(x, BLOCK)
}
#[inline]
pub fn world_to_block_y(y: i32) -> i32 {
    floor_div(y, BLOCK)
}
#[inline]
pub fn world_to_block_z(z: i32) -> i32 {
    floor_div(z, BLOCK)
}

/// The weapon classes a save may carry (equip.rs `WEAPONS`).
pub fn equip_weapon_valid(w: u8) -> bool {
    matches!(w, TOOL_NONE | TOOL_SWORD | TOOL_AXE | TOOL_PICK | TOOL_SHOVEL)
}

#[cfg(test)]
pub static TEST_MODE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());


// ---- UI stubs used by shared PS1 modules (bow held model, etc.). The PC
// renderer draws its own UI directly; these keep shared modules host-buildable.
pub fn ui_quad_flat(_v: [(i16, i16); 4], _r: u8, _g: u8, _b: u8) {}
pub fn ui_line_raw(_x0: i16, _y0: i16, _x1: i16, _y1: i16, _r: u8, _g: u8, _b: u8) {}
