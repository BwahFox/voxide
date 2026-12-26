//! Block/item metadata and rules shared with the PS1 game (names, drops,
//! hardness, tool classes, textures from game/src/tex.rs).

use crate::bstate;
use crate::tex;
use crate::{
    kind_of, AIR, BED, BOW, BRICK, BUCKET, CACTUS, CHEST, CLAY, COAL_ORE, COBBLE, COOKED_MEAT,
    CRAFT_TABLE, DIAMOND_ORE, DIRT, DOOR_C, ENCHANT, FENCE, FIRE, FLINT_STEEL, FLOWER_R, FLOWER_Y,
    FURNACE, GLASS, GOLD_ORE, GRASS, GUNPOWDER, IRON_INGOT, IRON_ORE, JUKEBOX, LADDER, LAVA, LEAVES,
    LEVER, LUMISTONE, OBSIDIAN, PISTON, PISTON_HEAD, PLANK, RAW_MEAT, RSTORCH, SAND, SAPLING, SIGN,
    SLAB, SNOW, STAIRS_E, STAIRS_N, STAIRS_S, STAIRS_W, STONE, STRING, TALL_GRASS, TNT, TORCH,
    VOID_STONE, WATER, WHEAT, WHEAT_RIPE, WIRE, WOOD, WOOL, ARMOR0, BOAT, MINECART, RAIL,
};

/// Blocks the hotbar lets you place (same order as game/src/main.rs).
pub const PLACEABLE: [u8; 68] = [
    GRASS,
    DIRT,
    STONE,
    COBBLE,
    SLAB,
    STAIRS_N,
    BRICK,
    OBSIDIAN,
    crate::CINDERSTONE,
    crate::SINK_SAND,
    crate::LUMISTONE,
    crate::VOID_STONE,
    WOOD,
    PLANK,
    FENCE,
    LEAVES,
    SAND,
    SNOW,
    GLASS,
    WOOL,
    FLINT_STEEL,
    crate::VOID_EYE,
    crate::BOTTLE,
    crate::POTION_SPEED,
    crate::POTION_STRENGTH,
    crate::POTION_REGEN,
    crate::POTION_FIRE,
    LADDER,
    DOOR_C,
    CRAFT_TABLE,
    CHEST,
    FURNACE,
    JUKEBOX,
    SIGN,
    ENCHANT,
    BED,
    WIRE,
    TORCH,
    RSTORCH,
    LEVER,
    PISTON,
    TNT,
    CACTUS,
    crate::SEEDS,
    SAPLING,
    crate::WHEAT_ITEM,
    crate::BONEMEAL,
    BOW,
    crate::FISHING_ROD,
    BUCKET,
    crate::WATER_BUCKET,
    crate::LAVA_BUCKET,
    crate::ORANGE_WOOL,
    crate::MAGENTA_WOOL,
    crate::LIGHT_BLUE_WOOL,
    crate::YELLOW_WOOL,
    crate::LIME_WOOL,
    crate::PINK_WOOL,
    crate::GRAY_WOOL,
    crate::LIGHT_GRAY_WOOL,
    crate::CYAN_WOOL,
    crate::PURPLE_WOOL,
    crate::BLUE_WOOL,
    crate::BROWN_WOOL,
    crate::GREEN_WOOL,
    crate::RED_WOOL,
    crate::BLACK_WOOL,
    RAIL,
];

const TAB_MATERIALS: [u8; 18] = [
    COAL_ORE, IRON_ORE, IRON_INGOT, GOLD_ORE, DIAMOND_ORE, crate::STICK, STRING, crate::BONE,
    GUNPOWDER, crate::ARROW, CLAY, crate::SUGAR_CANE, crate::EMBER_CAP, crate::EMBER_ROD,
    crate::MAGMA_PASTE, crate::WAILER_TEAR, crate::VOID_PEARL, crate::POTION_AWKWARD,
];

pub fn is_material(item: u8) -> bool {
    TAB_MATERIALS.contains(&item)
}

pub fn in_placeable(item: u8) -> bool {
    PLACEABLE.contains(&item) || item == BOAT || item == MINECART
}

pub fn holdable(item: u8) -> bool {
    in_placeable(item)
        || is_material(item)
        || crate::armor_piece(item).is_some()
        || crate::inventory::is_tool_item(item)
}

pub fn replaceable(b: u8) -> bool {
    b == AIR || crate::is_water(b) || crate::is_lava(b) || b == TALL_GRASS
}

pub fn block_name(block: u8) -> &'static str {
    const ARMOR_NAMES: [&str; 8] = [
        "HELMET",
        "CHESTPLATE",
        "LEGGINGS",
        "BOOTS",
        "DIA HELMET",
        "DIA CHEST",
        "DIA LEGS",
        "DIA BOOTS",
    ];
    match kind_of(block) {
        GRASS => "GRASS",
        DIRT => "DIRT",
        STONE => "STONE",
        WOOD => "WOOD",
        LEAVES => "LEAVES",
        SAND => "SAND",
        WATER | crate::WATER_F1..=crate::WATER_F7 => "WATER",
        SLAB => "SLAB",
        FIRE => "FIRE",
        OBSIDIAN => "OBSIDIAN",
        crate::CINDERSTONE => "CINDER",
        crate::SINK_SAND => "SINKSAND",
        LUMISTONE => "LUMISTN",
        crate::PORTAL => "PORTAL",
        FLINT_STEEL => "FLINT",
        crate::EMBER_CAP => "EMBERCAP",
        crate::BOTTLE => "BOTTLE",
        crate::POTION_AWKWARD => "AWKWARD",
        crate::POTION_SPEED => "SPEED",
        crate::POTION_STRENGTH => "STRENGTH",
        crate::POTION_REGEN => "REGEN",
        crate::POTION_FIRE => "FIRERES",
        VOID_STONE => "VOIDROCK",
        crate::VOID_PORTAL => "VOIDPORT",
        crate::VOID_EYE => "EYE",
        STRING => "STRING",
        crate::SUGAR_CANE => "CANE",
        crate::VOID_PEARL => "PEARL",
        crate::EMBER_ROD => "EMBERROD",
        crate::WAILER_TEAR => "TEAR",
        crate::MAGMA_PASTE => "MAGMA",
        STAIRS_N | STAIRS_E | STAIRS_S | STAIRS_W => "STAIRS",
        FENCE => "FENCE",
        COAL_ORE => "COAL",
        IRON_ORE => "IRON",
        GOLD_ORE => "GOLD",
        DIAMOND_ORE => "DIAMOND",
        LAVA | crate::LAVA_F1..=crate::LAVA_F3 => "LAVA",
        SNOW => "SNOW",
        GLASS => "GLASS",
        CHEST => "CHEST",
        JUKEBOX => "JUKEBOX",
        SIGN => "SIGN",
        CRAFT_TABLE => "CRAFT TABLE",
        FURNACE => "FURNACE",
        BED => "BED",
        WIRE => "WIRE",
        TORCH => "TORCH",
        PISTON | PISTON_HEAD => "PISTON",
        TNT => "TNT",
        WHEAT | WHEAT_RIPE | crate::WHEAT_ITEM => "WHEAT",
        crate::SEEDS => "SEEDS",
        crate::BREAD => "BREAD",
        BOW => "BOW",
        crate::ARROW => "ARROW",
        WOOL => "WOOL",
        crate::ORANGE_WOOL => "ORANGE WOOL",
        crate::MAGENTA_WOOL => "MAGENTA WOOL",
        crate::LIGHT_BLUE_WOOL => "LIGHT BLUE WOOL",
        crate::YELLOW_WOOL => "YELLOW WOOL",
        crate::LIME_WOOL => "LIME WOOL",
        crate::PINK_WOOL => "PINK WOOL",
        crate::GRAY_WOOL => "GRAY WOOL",
        crate::LIGHT_GRAY_WOOL => "LIGHT GRAY WOOL",
        crate::CYAN_WOOL => "CYAN WOOL",
        crate::PURPLE_WOOL => "PURPLE WOOL",
        crate::BLUE_WOOL => "BLUE WOOL",
        crate::BROWN_WOOL => "BROWN WOOL",
        crate::GREEN_WOOL => "GREEN WOOL",
        crate::RED_WOOL => "RED WOOL",
        crate::BLACK_WOOL => "BLACK WOOL",
        LADDER => "LADDER",
        BUCKET => "BUCKET",
        crate::WATER_BUCKET => "WATERBKT",
        crate::LAVA_BUCKET => "LAVABKT",
        crate::BONE => "BONE",
        crate::BONEMEAL => "BONEMEAL",
        crate::FISHING_ROD => "ROD",
        COBBLE => "COBBLE",
        ENCHANT => "ENCHANT",
        IRON_INGOT => "INGOT",
        PLANK => "PLANK",
        crate::STICK => "STICK",
        SAPLING => "SAPLING",
        RAW_MEAT => "RAW MEAT",
        COOKED_MEAT => "STEAK",
        crate::RAW_FISH => "RAW FISH",
        GUNPOWDER => "POWDER",
        DOOR_C => "DOOR",
        RSTORCH => "RSTORCH",
        LEVER => "LEVER",
        CACTUS => "CACTUS",
        CLAY => "CLAY",
        BRICK => "BRICK",
        FLOWER_R | FLOWER_Y => "FLOWER",
        TALL_GRASS => "TALLGRASS",
        BOAT => "BOAT",
        MINECART => "CART",
        RAIL => "RAIL",
        94..=101 => ARMOR_NAMES[(block - ARMOR0) as usize],
        _ if crate::inventory::tool_item_info(block).is_some() => {
            match crate::inventory::tool_item_info(block).unwrap().0 {
                crate::TOOL_AXE => "AXE",
                crate::TOOL_SHOVEL => "SHOVEL",
                crate::TOOL_SWORD => "SWORD",
                _ => "PICKAXE",
            }
        }
        _ => "BLOCK",
    }
}

pub fn drop_of(block: u8) -> u8 {
    match kind_of(block) {
        GRASS => DIRT,
        STONE => COBBLE,
        STAIRS_E | STAIRS_S | STAIRS_W => STAIRS_N,
        TALL_GRASS => crate::SEEDS,
        PISTON_HEAD | LEAVES | WATER | crate::WATER_F1..=crate::WATER_F7 | LAVA
        | crate::LAVA_F1..=crate::LAVA_F3 | FIRE | FLOWER_R | FLOWER_Y => AIR,
        SIGN => SIGN,
        // Stateful blocks (doors, beds, wall torches, levers, ...) are stored
        // as ids >= 128; their dropped item is the base kind, not the cell id.
        _ => kind_of(block),
    }
}

pub fn block_hardness100(block: u8) -> i32 {
    match kind_of(block) {
        WIRE | TORCH | RSTORCH | WHEAT | WHEAT_RIPE | SAPLING | FLOWER_R | FLOWER_Y
        | TALL_GRASS | FIRE | crate::SUGAR_CANE | TNT | crate::EMBER_CAP => 0,
        LEAVES | SNOW | BED => 20,
        GLASS | LUMISTONE => 30,
        LADDER | RAIL | CACTUS | crate::CINDERSTONE => 40,
        LEVER => 50,
        DIRT | SAND | crate::SINK_SAND => 50,
        GRASS | CLAY => 60,
        WOOL | crate::ORANGE_WOOL..=crate::BLACK_WOOL => 80,
        STONE | PISTON | PISTON_HEAD => 150,
        WOOD | PLANK | COBBLE | BRICK | FENCE | JUKEBOX | SIGN => 200,
        SLAB | STAIRS_N | STAIRS_E | STAIRS_S | STAIRS_W => 200,
        CHEST | CRAFT_TABLE => 250,
        COAL_ORE | IRON_ORE | GOLD_ORE | DIAMOND_ORE | VOID_STONE | DOOR_C => 300,
        FURNACE => 350,
        ENCHANT => 500,
        OBSIDIAN => 5000,
        _ => -1,
    }
}

pub const TOOL_SPEED: [i32; 5] = [1, 2, 4, 6, 8];

pub fn tool_for(block: u8) -> u8 {
    use crate::*;
    match kind_of(block) {
        STONE | COBBLE | BRICK | OBSIDIAN | FURNACE | ENCHANT | SLAB | STAIRS_N | STAIRS_E
        | STAIRS_S | STAIRS_W | PISTON | PISTON_HEAD | crate::CINDERSTONE | VOID_STONE | COAL_ORE
        | IRON_ORE | GOLD_ORE | DIAMOND_ORE => TOOL_PICK,
        WOOD | PLANK | FENCE | CHEST | CRAFT_TABLE | JUKEBOX | SIGN | DOOR_C | LADDER | BED => {
            TOOL_AXE
        }
        GRASS | DIRT | SAND | crate::SINK_SAND | SNOW | CLAY => TOOL_SHOVEL,
        _ => TOOL_NONE,
    }
}

pub fn tool_tier(p: &crate::save::Player, class: u8) -> u8 {
    p.tool_tier(class)
}

pub fn mine_min_tier(block: u8) -> u8 {
    match kind_of(block) {
        STONE | COBBLE | PISTON | PISTON_HEAD | FURNACE | COAL_ORE | ENCHANT => 1,
        IRON_ORE => 2,
        GOLD_ORE | DIAMOND_ORE => 3,
        OBSIDIAN => 4,
        _ => 0,
    }
}

pub fn can_harvest(p: &crate::save::Player, block: u8) -> bool {
    use crate::*;
    let (class, tier) = p.held_tool();
    match kind_of(block) {
        STONE | COBBLE | BRICK | SLAB | STAIRS_N | STAIRS_E | STAIRS_S | STAIRS_W | FURNACE
        | ENCHANT | crate::CINDERSTONE | VOID_STONE | COAL_ORE | IRON_ORE | GOLD_ORE | DIAMOND_ORE
        | OBSIDIAN => class == TOOL_PICK && tier >= mine_min_tier(block).max(1),
        SNOW => class == TOOL_SHOVEL && tier >= 1,
        _ => true,
    }
}

/// Sim ticks to break a block (0 = instant). Same formula as the PS1 game.
pub fn break_ticks(
    p: &crate::save::Player,
    block: u8,
    wet_head: bool,
    grounded: bool,
) -> u32 {
    let h100 = block_hardness100(block);
    if h100 == 0 {
        return 0;
    }
    if crate::mode::creative() {
        return 0;
    }
    let tier = tool_tier(p, tool_for(block)).min(4) as usize;
    let mut speed = TOOL_SPEED[tier];
    if tier > 0 && p.efficiency > 0 {
        let e = p.efficiency as i32;
        speed += e * e + 1;
    }
    let f = if can_harvest(p, block) { 30 } else { 100 };
    let mut game = (h100 * f + speed * 100 - 1) / (speed * 100);
    if wet_head {
        game *= 5;
    }
    if !grounded {
        game *= 5;
    }
    if game <= 1 {
        0
    } else {
        crate::units::java_ticks(game) as u32
    }
}

pub fn stairs_for_yaw(yaw: u16) -> u8 {
    let q = (((yaw as i32 & 0x0FFF) + 512) >> 10) & 3;
    match q {
        0 => STAIRS_N,
        1 => STAIRS_E,
        2 => STAIRS_S,
        _ => STAIRS_W,
    }
}

/// Atlas tile for a block face, direction order +X -X +Y -Y +Z -Z.
pub fn face_tile(block: u8, dir: usize) -> u8 {
    use crate::*;
    if bstate::is_sign(block) {
        return tex::T_SIGN;
    }
    match kind_of(block) {
        GRASS => match dir {
            2 => tex::T_GRASS_TOP,
            3 => tex::T_DIRT,
            _ => tex::T_GRASS_SIDE,
        },
        DIRT => tex::T_DIRT,
        STONE => tex::T_STONE,
        WOOD => match dir {
            2 | 3 => tex::T_WOOD_TOP,
            _ => tex::T_WOOD_SIDE,
        },
        LEAVES => tex::T_LEAVES,
        SAPLING => tex::T_LEAVES,
        DOOR_C => match dir {
            2 | 3 => tex::T_DOOR,
            _ => tex::T_DOOR,
        },
        CACTUS => tex::T_CACTUS,
        CLAY => tex::T_CLAY,
        BRICK => tex::T_BRICK,
        SAND => tex::T_SAND,
        WATER | WATER_F1..=WATER_F7 => tex::T_WATER,
        SLAB | STAIRS_N | STAIRS_E | STAIRS_S | STAIRS_W => tex::T_COBBLE,
        FLINT_STEEL => tex::T_FIRE,
        EMBER_CAP => tex::T_CROP_RIPE,
        VOID_STONE => tex::T_VOID_STONE,
        VOID_EYE | VOID_PEARL => tex::T_PORTAL,
        STRING => tex::T_WOOL,
        EMBER_ROD => tex::T_FACE_EMBER,
        WAILER_TEAR => tex::T_FACE_WAILER,
        MAGMA_PASTE => tex::T_LAVA,
        SUGAR_CANE => tex::T_CROP_YOUNG,
        BOTTLE => tex::T_SNOW_TOP,
        POTION_AWKWARD | POTION_SPEED | POTION_STRENGTH | POTION_REGEN | POTION_FIRE => {
            tex::T_PORTAL
        }
        FENCE => tex::T_WOOD_SIDE,
        COAL_ORE => tex::T_COAL,
        IRON_ORE => tex::T_IRON,
        GOLD_ORE => tex::T_GOLD,
        DIAMOND_ORE => tex::T_DIAMOND,
        LAVA | LAVA_F1..=LAVA_F3 => tex::T_LAVA,
        FIRE => tex::T_FIRE,
        OBSIDIAN => tex::T_OBSIDIAN,
        CINDERSTONE => tex::T_CINDERSTONE,
        SINK_SAND => tex::T_SINK_SAND,
        LUMISTONE => tex::T_LUMISTONE,
        SNOW => match dir {
            2 => tex::T_SNOW_TOP,
            3 => tex::T_DIRT,
            _ => tex::T_SNOW_SIDE,
        },
        GLASS => tex::T_SNOW_TOP,
        CHEST => match dir {
            2 | 3 => tex::T_WOOD_TOP,
            _ => tex::T_CHEST,
        },
        CRAFT_TABLE => match dir {
            2 | 3 => tex::T_CRAFT_TOP,
            _ => tex::T_CRAFT_SIDE,
        },
        FURNACE => match dir {
            2 | 3 => tex::T_STONE,
            _ => tex::T_FURNACE,
        },
        JUKEBOX => match dir {
            2 | 3 => tex::T_PLANK,
            _ => tex::T_JUKEBOX,
        },
        BED => match dir {
            2 => tex::T_BED_FOOT,
            3 => tex::T_PLANK,
            _ => tex::T_BED_SIDE,
        },
        WIRE => tex::T_COAL,
        TORCH | RSTORCH => tex::T_TORCH,
        LEVER => tex::T_COBBLE,
        PISTON => tex::T_WOOD_TOP,
        TNT => tex::T_TNT,
        WHEAT => tex::T_LEAVES,
        WHEAT_RIPE => tex::T_WHEAT_RIPE,
        SEEDS => tex::T_GRASS_TOP,
        WHEAT_ITEM => tex::T_WHEAT_RIPE,
        BONEMEAL => tex::T_WOOL,
        FISHING_ROD => tex::T_WOOD_SIDE,
        BOW => tex::T_WOOD_SIDE,
        BUCKET => tex::T_IRON,
        WATER_BUCKET => tex::T_WATER,
        LAVA_BUCKET => tex::T_LAVA,
        PLANK => tex::T_PLANK,
        WOOL => tex::T_WOOL,
        crate::ORANGE_WOOL..=crate::BLACK_WOOL => {
            tex::WOOL_MATERIAL_BASE + (kind_of(block) - crate::ORANGE_WOOL)
        }
        LADDER => tex::T_LADDER,
        COBBLE => tex::T_COBBLE,
        RAIL => tex::T_WOOD_SIDE,
        ENCHANT => tex::T_DIAMOND,
        FLOWER_R => tex::T_FLOWER_R,
        FLOWER_Y => tex::T_FLOWER_Y,
        TALL_GRASS => tex::T_TALLGRASS,
        _ => tex::T_STONE,
    }
}

pub fn armor_tile(slot: usize) -> u8 {
    match slot {
        0 => tex::T_I_HELMET,
        1 => tex::T_I_ARMOR,
        2 => tex::T_I_LEGGINGS,
        _ => tex::T_I_BOOTS,
    }
}

/// The item icon tile used by the inventory/hotbar (game/src/main.rs icon_tile).
pub fn icon_tile(item: u8) -> u8 {
    use crate::*;
    match item {
        COAL_ORE => tex::T_I_COAL,
        IRON_INGOT => tex::T_I_INGOT,
        crate::STICK => tex::T_I_STICK,
        STRING => tex::T_I_STRING,
        crate::BONE => tex::T_I_BONE,
        GUNPOWDER => tex::T_I_POWDER,
        crate::ARROW => tex::T_I_ARROW,
        RAW_MEAT => tex::T_I_RAW_MEAT,
        COOKED_MEAT => tex::T_I_STEAK,
        crate::BREAD => tex::T_I_BREAD,
        crate::RAW_FISH => tex::T_I_RAW_MEAT,
        crate::SEEDS => tex::T_I_SEEDS,
        BOW => tex::T_I_BOW,
        BUCKET => tex::T_I_BUCKET,
        crate::WATER_BUCKET => tex::T_I_WATER_BUCKET,
        crate::LAVA_BUCKET => tex::T_I_LAVA_BUCKET,
        TORCH => tex::T_I_TORCH,
        RSTORCH => tex::T_I_RSTORCH,
        LEVER => tex::T_I_LEVER,
        FLINT_STEEL => tex::T_I_FLINT,
        crate::BOTTLE => tex::T_I_BOTTLE,
        crate::POTION_AWKWARD => tex::T_I_POT_AWKWARD,
        crate::POTION_SPEED => tex::T_I_POT_SPEED,
        crate::POTION_STRENGTH => tex::T_I_POT_STRENGTH,
        crate::POTION_REGEN => tex::T_I_POT_REGEN,
        crate::POTION_FIRE => tex::T_I_POT_FIRE,
        crate::BONEMEAL => tex::T_I_BONEMEAL,
        WIRE => tex::T_I_WIRE,
        crate::SUGAR_CANE => tex::T_I_SUGAR_CANE,
        crate::WHEAT_ITEM => tex::T_I_WHEAT,
        crate::FISHING_ROD => tex::T_I_FISHING_ROD,
        crate::EMBER_CAP => tex::T_I_EMBER_CAP,
        crate::EMBER_ROD => tex::T_I_EMBER_ROD,
        crate::WAILER_TEAR => tex::T_I_WAILER_TEAR,
        crate::MAGMA_PASTE => tex::T_I_MAGMA_PASTE,
        crate::VOID_PEARL => tex::T_I_VOID_PEARL,
        crate::VOID_EYE => tex::T_I_VOID_EYE,
        BOAT => tex::T_I_BOAT,
        MINECART => tex::T_I_MINECART,
        RAIL => tex::T_I_RAIL,
        FURNACE => tex::T_I_FURNACE,
        BED => tex::T_I_BED,
        PISTON => tex::T_I_PISTON,
        ENCHANT => tex::T_I_ENCHANT,
        FENCE => tex::T_I_FENCE,
        GLASS => tex::T_I_GLASS,
        SLAB => tex::T_I_SLAB,
        STAIRS_N => tex::T_I_STAIRS,
        SAPLING => tex::T_SAPLING_CROSS,
        _ => {
            if let Some((class, _tier)) = crate::inventory::tool_item_info(item) {
                tool_tile(class)
            } else if let Some((t, slot)) = crate::armor_piece(item) {
                let _ = t;
                armor_tile(slot)
            } else {
                face_tile(item, 0)
            }
        }
    }
}

/// Atlas tile for a tool class (wood/stone/iron/diamond share the shape and
/// are coloured by `tool_tint`).
pub fn tool_tile(class: u8) -> u8 {
    match class {
        crate::TOOL_AXE => tex::T_AXE,
        crate::TOOL_SHOVEL => tex::T_SHOVEL,
        crate::TOOL_SWORD => tex::T_SWORD,
        _ => tex::T_PICK,
    }
}

/// Tier colour: wood, stone, iron, diamond.
pub fn tool_tint(tier: u8) -> (u8, u8, u8) {
    match tier {
        1 => (140, 100, 55),
        2 => (115, 115, 120),
        3 => (205, 205, 210),
        _ => (90, 220, 220),
    }
}

pub fn armor_tint(tier: usize) -> (u8, u8, u8) {
    if tier == 0 {
        (146, 146, 152)
    } else {
        (90, 220, 220)
    }
}

/// Face shade (0..128) from game/src/main.rs face_tint, before sky light.
pub fn face_shade(dir: usize) -> u8 {
    match dir {
        2 => 128,
        4 | 5 => 102,
        0 | 1 => 77,
        _ => 64,
    }
}

pub fn is_cross_plant(b: u8) -> bool {
    let k = kind_of(b);
    matches!(
        k,
        WHEAT | WHEAT_RIPE | SAPLING | FLOWER_R | FLOWER_Y | TALL_GRASS | FIRE
    ) || b == crate::PORTAL
        || b == crate::VOID_PORTAL
        || k == crate::EMBER_CAP
        || k == crate::SUGAR_CANE
}

#[cfg(test)]
mod drop_tests {
    use super::*;
    use crate::{bstate, save::Player};

    #[test]
    fn every_door_cell_drops_the_door_item_not_an_ext_id() {
        for facing in 0..4u8 {
            for upper in [false, true] {
                for open in [false, true] {
                    let cell = bstate::door(upper, facing, open);
                    let item = drop_of(cell);
                    assert_eq!(item, DOOR_C, "cell {cell} -> item {item}");
                    assert!(item < 128);
                }
            }
        }
        // Other stateful blocks too: bed, wall torch, lever, ladder, piston.
        assert_eq!(drop_of(bstate::bed(true, 3)), BED);
        assert_eq!(drop_of(bstate::make(TORCH, 4)), TORCH);
        assert_eq!(drop_of(bstate::lever(3, true)), LEVER);
        assert_eq!(drop_of(bstate::make(LADDER, 2)), LADDER);
        assert_eq!(drop_of(bstate::piston(4, true)), PISTON);
        assert_eq!(drop_of(bstate::piston_head(5)), AIR);
    }

    #[test]
    fn picking_up_a_dropped_door_cell_never_panics_and_stores_the_door() {
        let mut p = Player::new_at(0, 0, 0);
        // Simulate the old bad path too: an ext cell handed straight to inv_give.
        let bad_door = bstate::door(true, 3, true);
        assert!(bad_door >= 128);
        assert_eq!(p.inv_give(bad_door, 1), 0);
        assert_eq!(p.inv_count(DOOR_C), 1);
        // Invalid palette cells are rejected rather than indexing out of bounds.
        assert_eq!(p.inv_give(255, 1), 1);
        assert_eq!(p.inv_count(DOOR_C), 1);
    }
}

/// A whole solid cube redstone can stand on and cannot pass through.
pub fn is_sturdy(b: u8) -> bool {
    b != AIR
        && crate::shape::solid(b) == crate::shape::Solid::Full
        && !crate::shape::is_shape(b)
        && !crate::is_water(b)
        && !crate::is_lava(b)
        && !is_cross_plant(b)
        && !matches!(kind_of(b), LEAVES | GLASS | CACTUS | LAVA)
}

/// Open or close both halves of the door at (x, y, z).
pub fn set_door(x: i32, y: i32, z: i32, open: bool) {
    let b = crate::get_block_i32(x, y, z);
    if !bstate::is_door(b) || bstate::door_open(b) == open {
        return;
    }
    let low = if bstate::door_upper(b) { y - 1 } else { y };
    for half in 0..2 {
        let cy = low + half;
        let c = crate::get_block_i32(x, cy, z);
        if bstate::is_door(c) {
            crate::shim::put_block(
                x,
                cy,
                z,
                bstate::door_hinged(
                    half == 1,
                    bstate::door_facing(c),
                    open,
                    bstate::door_hinge(c),
                ),
            );
        }
    }
    crate::shim::sfx::door(open);
}

fn is_pushable(b: u8) -> bool {
    let k = kind_of(b);
    b != AIR
        && !crate::is_water(b)
        && !crate::is_lava(b)
        && !bstate::piston_extended(b)
        && !matches!(
            k,
            PISTON_HEAD | CHEST | FURNACE | JUKEBOX | SIGN | OBSIDIAN | ENCHANT | crate::PORTAL | crate::VOID_PORTAL
        )
}

fn gives_way(b: u8) -> bool {
    b == AIR
        || crate::is_water(b)
        || crate::is_lava(b)
        || is_cross_plant(b)
        || crate::shape::solid(b) == crate::shape::Solid::No
}

fn body_in(x: i32, y: i32, z: i32) -> bool {
    let (px, py, pz) = unsafe { crate::tnt::PLAYER_POS };
    let (x0, y0, z0) = (x * crate::BLOCK, y * crate::BLOCK, z * crate::BLOCK);
    px + crate::PLAYER_HALF_W > x0
        && px - crate::PLAYER_HALF_W < x0 + crate::BLOCK
        && py + crate::PLAYER_HEIGHT > y0
        && py < y0 + crate::BLOCK
        && pz + crate::PLAYER_HALF_W > z0
        && pz - crate::PLAYER_HALF_W < z0 + crate::BLOCK
}

/// Drive the piston at (x, y, z) to `on` (extend or retract).
pub fn drive_piston(x: i32, y: i32, z: i32, on: bool) {
    let b = crate::get_block_i32(x, y, z);
    if kind_of(b) != PISTON {
        return;
    }
    let d = bstate::piston_dir(b);
    if on && !bstate::piston_extended(b) {
        extend_piston(x, y, z, d);
    } else if !on && bstate::piston_extended(b) {
        retract_piston(x, y, z, d);
    }
    crate::shim::sfx::piston(on);
}

fn extend_piston(x: i32, y: i32, z: i32, d: u8) {
    let (dx, dy, dz) = crate::DIRS[d as usize];
    let (sx, sy, sz) = (x + dx, y + dy, z + dz);
    let mut n = 0i32;
    loop {
        let c = crate::get_block_i32(sx + dx * n, sy + dy * n, sz + dz * n);
        if gives_way(c) {
            break;
        }
        if !is_pushable(c) || n >= 12 {
            return;
        }
        n += 1;
    }
    let mut i = 0;
    while i <= n {
        if body_in(sx + dx * i, sy + dy * i, sz + dz * i) {
            return;
        }
        i += 1;
    }
    let end = crate::get_block_i32(sx + dx * n, sy + dy * n, sz + dz * n);
    if end != AIR && !crate::is_water(end) && !crate::is_lava(end) {
        crate::shim::put_block(sx + dx * n, sy + dy * n, sz + dz * n, AIR);
    }
    let mut i = n;
    while i > 0 {
        let from = crate::get_block_i32(sx + dx * (i - 1), sy + dy * (i - 1), sz + dz * (i - 1));
        crate::shim::put_block(sx + dx * i, sy + dy * i, sz + dz * i, from);
        i -= 1;
    }
    crate::shim::put_block(sx, sy, sz, bstate::piston_head(d));
    crate::shim::put_block(x, y, z, bstate::piston(d, true));
}

fn retract_piston(x: i32, y: i32, z: i32, d: u8) {
    let (dx, dy, dz) = crate::DIRS[d as usize];
    let hx = x + dx;
    let hy = y + dy;
    let hz = z + dz;
    crate::shim::put_block(x, y, z, bstate::piston(d, false));
    if kind_of(crate::get_block_i32(hx, hy, hz)) == PISTON_HEAD {
        crate::shim::put_block(hx, hy, hz, AIR);
        let bx = hx + dx;
        let by = hy + dy;
        let bz = hz + dz;
        let b = crate::get_block_i32(bx, by, bz);
        if b != AIR && !crate::is_water(b) && !crate::is_lava(b) && is_pushable(b) {
            crate::shim::put_block(bx, by, bz, AIR);
            crate::shim::put_block(hx, hy, hz, b);
        }
    }
}
