//! Crafting recipes, copied verbatim from game/src/main.rs so both versions
//! craft the same things from the same ingredients. (Generated from the PS1
//! source; keep in sync when recipes change there.)

use crate::*;

#[derive(Copy, Clone)]
pub struct Recipe {
    pub in_item: [u8; 2],
    pub in_qty: [u16; 2],
    pub n_in: u8,
    pub out: u8,
    pub out_qty: u16,
    pub label: &'static str,
}

pub const RECIPES: [Recipe; 75] = [
    Recipe { in_item: [PLANK, 0], in_qty: [4, 0], n_in: 1, out: CRAFT_TABLE, out_qty: 1, label: "CRAFT TABLE" },
    Recipe { in_item: [PLANK, 0], in_qty: [6, 0], n_in: 1, out: DOOR_C, out_qty: 3, label: "DOOR" },
    Recipe { in_item: [WOOD, 0], in_qty: [1, 0], n_in: 1, out: PLANK, out_qty: 4, label: "PLANKS" },
    Recipe { in_item: [PLANK, 0], in_qty: [2, 0], n_in: 1, out: STICK, out_qty: 4, label: "STICKS" },
    Recipe { in_item: [PLANK, 0], in_qty: [8, 0], n_in: 1, out: CHEST, out_qty: 1, label: "CHEST" },
    Recipe { in_item: [PLANK, DIAMOND_ORE], in_qty: [8, 1], n_in: 2, out: JUKEBOX, out_qty: 1, label: "JUKEBOX" },
    Recipe { in_item: [PLANK, STICK], in_qty: [6, 1], n_in: 2, out: SIGN, out_qty: 3, label: "SIGN" },
    Recipe { in_item: [COBBLE, 0], in_qty: [3, 0], n_in: 1, out: SLAB, out_qty: 6, label: "SLABS" },
    Recipe { in_item: [COBBLE, 0], in_qty: [6, 0], n_in: 1, out: STAIRS_N, out_qty: 4, label: "STAIRS" },
    Recipe { in_item: [IRON_ORE, COAL_ORE], in_qty: [1, 1], n_in: 2, out: FLINT_STEEL, out_qty: 1, label: "FLINT+STEEL" },
    Recipe { in_item: [GLASS, 0], in_qty: [3, 0], n_in: 1, out: BOTTLE, out_qty: 3, label: "BOTTLES" },
    Recipe { in_item: [BOTTLE, EMBER_CAP], in_qty: [1, 1], n_in: 2, out: POTION_AWKWARD, out_qty: 1, label: "AWKWARD POT" },
    Recipe { in_item: [POTION_AWKWARD, SUGAR_CANE], in_qty: [1, 1], n_in: 2, out: POTION_SPEED, out_qty: 1, label: "POT SPEED" },
    Recipe { in_item: [VOID_PEARL, EMBER_ROD], in_qty: [1, 1], n_in: 2, out: VOID_EYE, out_qty: 1, label: "VOID EYE" },
    Recipe { in_item: [POTION_AWKWARD, EMBER_ROD], in_qty: [1, 1], n_in: 2, out: POTION_STRENGTH, out_qty: 1, label: "POT STRENGTH" },
    Recipe { in_item: [POTION_AWKWARD, WAILER_TEAR], in_qty: [1, 1], n_in: 2, out: POTION_REGEN, out_qty: 1, label: "POT REGEN" },
    Recipe { in_item: [POTION_AWKWARD, MAGMA_PASTE], in_qty: [1, 1], n_in: 2, out: POTION_FIRE, out_qty: 1, label: "POT FIRERES" },
    Recipe { in_item: [EMBER_ROD, GUNPOWDER], in_qty: [1, 1], n_in: 2, out: MAGMA_PASTE, out_qty: 1, label: "MAGMA PASTE" },
    Recipe { in_item: [PLANK, STICK], in_qty: [4, 2], n_in: 2, out: FENCE, out_qty: 3, label: "FENCES" },
    Recipe { in_item: [COBBLE, 0], in_qty: [8, 0], n_in: 1, out: FURNACE, out_qty: 1, label: "FURNACE" },
    Recipe { in_item: [PLANK, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_PICK, out_qty: 1, label: "WOOD PICKAXE" },
    Recipe { in_item: [PLANK, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_AXE, out_qty: 1, label: "WOOD AXE" },
    Recipe { in_item: [PLANK, STICK], in_qty: [1, 2], n_in: 2, out: CRAFT_SHOVEL, out_qty: 1, label: "WOOD SHOVEL" },
    Recipe { in_item: [PLANK, STICK], in_qty: [2, 1], n_in: 2, out: CRAFT_SWORD, out_qty: 1, label: "WOOD SWORD" },
    Recipe { in_item: [COBBLE, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_PICK, out_qty: 2, label: "STONE PICKAXE" },
    Recipe { in_item: [COBBLE, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_AXE, out_qty: 2, label: "STONE AXE" },
    Recipe { in_item: [COBBLE, STICK], in_qty: [1, 2], n_in: 2, out: CRAFT_SHOVEL, out_qty: 2, label: "STONE SHOVEL" },
    Recipe { in_item: [COBBLE, STICK], in_qty: [2, 1], n_in: 2, out: CRAFT_SWORD, out_qty: 2, label: "STONE SWORD" },
    Recipe { in_item: [IRON_INGOT, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_PICK, out_qty: 3, label: "IRON PICKAXE" },
    Recipe { in_item: [IRON_INGOT, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_AXE, out_qty: 3, label: "IRON AXE" },
    Recipe { in_item: [IRON_INGOT, STICK], in_qty: [1, 2], n_in: 2, out: CRAFT_SHOVEL, out_qty: 3, label: "IRON SHOVEL" },
    Recipe { in_item: [IRON_INGOT, STICK], in_qty: [2, 1], n_in: 2, out: CRAFT_SWORD, out_qty: 3, label: "IRON SWORD" },
    Recipe { in_item: [DIAMOND_ORE, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_PICK, out_qty: 4, label: "DIAMOND PICKAXE" },
    Recipe { in_item: [DIAMOND_ORE, STICK], in_qty: [3, 2], n_in: 2, out: CRAFT_AXE, out_qty: 4, label: "DIAMOND AXE" },
    Recipe { in_item: [DIAMOND_ORE, STICK], in_qty: [1, 2], n_in: 2, out: CRAFT_SHOVEL, out_qty: 4, label: "DIAMOND SHOVEL" },
    Recipe { in_item: [DIAMOND_ORE, STICK], in_qty: [2, 1], n_in: 2, out: CRAFT_SWORD, out_qty: 4, label: "DIAMOND SWORD" },
    Recipe { in_item: [SAND, COAL_ORE], in_qty: [1, 1], n_in: 2, out: GLASS, out_qty: 1, label: "GLASS" },
    Recipe { in_item: [WOOL, PLANK], in_qty: [3, 3], n_in: 2, out: BED, out_qty: 1, label: "BED" },
    Recipe { in_item: [COAL_ORE, 0], in_qty: [1, 0], n_in: 1, out: WIRE, out_qty: 4, label: "WIRE" },
    Recipe { in_item: [COAL_ORE, STICK], in_qty: [1, 1], n_in: 2, out: TORCH, out_qty: 4, label: "TORCH" },
    Recipe { in_item: [STICK, 0], in_qty: [7, 0], n_in: 1, out: LADDER, out_qty: 3, label: "LADDER" },
    Recipe { in_item: [PLANK, IRON_INGOT], in_qty: [3, 1], n_in: 2, out: PISTON, out_qty: 1, label: "PISTON" },
    Recipe { in_item: [GUNPOWDER, SAND], in_qty: [5, 4], n_in: 2, out: TNT, out_qty: 1, label: "TNT" },
    Recipe { in_item: [WHEAT_ITEM, 0], in_qty: [3, 0], n_in: 1, out: BREAD, out_qty: 1, label: "BREAD" },
    Recipe { in_item: [IRON_INGOT, 0], in_qty: [5, 0], n_in: 1, out: CRAFT_HELMET, out_qty: 1, label: "IRON HELMET" },
    Recipe { in_item: [IRON_INGOT, 0], in_qty: [8, 0], n_in: 1, out: CRAFT_CHEST, out_qty: 1, label: "IRON CHEST" },
    Recipe { in_item: [IRON_INGOT, 0], in_qty: [7, 0], n_in: 1, out: CRAFT_LEGS, out_qty: 1, label: "IRON LEGGINGS" },
    Recipe { in_item: [IRON_INGOT, 0], in_qty: [4, 0], n_in: 1, out: CRAFT_BOOTS, out_qty: 1, label: "IRON BOOTS" },
    Recipe { in_item: [DIAMOND_ORE, 0], in_qty: [5, 0], n_in: 1, out: CRAFT_HELMET, out_qty: 2, label: "DIA HELMET" },
    Recipe { in_item: [DIAMOND_ORE, 0], in_qty: [8, 0], n_in: 1, out: CRAFT_CHEST, out_qty: 2, label: "DIAMOND CHEST" },
    Recipe { in_item: [DIAMOND_ORE, 0], in_qty: [7, 0], n_in: 1, out: CRAFT_LEGS, out_qty: 2, label: "DIA LEGGINGS" },
    Recipe { in_item: [DIAMOND_ORE, 0], in_qty: [4, 0], n_in: 1, out: CRAFT_BOOTS, out_qty: 2, label: "DIA BOOTS" },
    Recipe { in_item: [STICK, STRING], in_qty: [3, 3], n_in: 2, out: BOW, out_qty: 1, label: "BOW" },
    Recipe { in_item: [STICK, COAL_ORE], in_qty: [1, 1], n_in: 2, out: ARROW, out_qty: 4, label: "ARROWS" },
    Recipe { in_item: [IRON_INGOT, 0], in_qty: [3, 0], n_in: 1, out: BUCKET, out_qty: 1, label: "BUCKET" },
    Recipe { in_item: [BONE, 0], in_qty: [1, 0], n_in: 1, out: BONEMEAL, out_qty: 3, label: "BONEMEAL" },
    Recipe { in_item: [STICK, STRING], in_qty: [3, 2], n_in: 2, out: FISHING_ROD, out_qty: 1, label: "FISH ROD" },
    Recipe { in_item: [OBSIDIAN, DIAMOND_ORE], in_qty: [4, 2], n_in: 2, out: ENCHANT, out_qty: 1, label: "ENCHANT TBL" },
    Recipe { in_item: [WIRE, STICK], in_qty: [1, 1], n_in: 2, out: RSTORCH, out_qty: 1, label: "REDSTONE TORCH" },
    Recipe { in_item: [STICK, COBBLE], in_qty: [1, 1], n_in: 2, out: LEVER, out_qty: 1, label: "LEVER" },
    // Colored wool: one white wool + the item that lends its color.
    Recipe { in_item: [WOOL, MAGMA_PASTE], in_qty: [1, 1], n_in: 2, out: ORANGE_WOOL, out_qty: 1, label: "ORANGE WOOL" },
    Recipe { in_item: [WOOL, POTION_REGEN], in_qty: [1, 1], n_in: 2, out: MAGENTA_WOOL, out_qty: 1, label: "MAGENTA WOOL" },
    Recipe { in_item: [WOOL, GLASS], in_qty: [1, 1], n_in: 2, out: LIGHT_BLUE_WOOL, out_qty: 1, label: "LIGHT BLUE WOOL" },
    Recipe { in_item: [WOOL, WHEAT_ITEM], in_qty: [1, 1], n_in: 2, out: YELLOW_WOOL, out_qty: 1, label: "YELLOW WOOL" },
    Recipe { in_item: [WOOL, SAPLING], in_qty: [1, 1], n_in: 2, out: LIME_WOOL, out_qty: 1, label: "LIME WOOL" },
    Recipe { in_item: [WOOL, RAW_MEAT], in_qty: [1, 1], n_in: 2, out: PINK_WOOL, out_qty: 1, label: "PINK WOOL" },
    Recipe { in_item: [WOOL, STONE], in_qty: [1, 1], n_in: 2, out: GRAY_WOOL, out_qty: 1, label: "GRAY WOOL" },
    Recipe { in_item: [WOOL, IRON_INGOT], in_qty: [1, 1], n_in: 2, out: LIGHT_GRAY_WOOL, out_qty: 1, label: "LIGHT GRAY WOOL" },
    Recipe { in_item: [WOOL, DIAMOND_ORE], in_qty: [1, 1], n_in: 2, out: CYAN_WOOL, out_qty: 1, label: "CYAN WOOL" },
    Recipe { in_item: [WOOL, OBSIDIAN], in_qty: [1, 1], n_in: 2, out: PURPLE_WOOL, out_qty: 1, label: "PURPLE WOOL" },
    Recipe { in_item: [WOOL, CLAY], in_qty: [1, 1], n_in: 2, out: BLUE_WOOL, out_qty: 1, label: "BLUE WOOL" },
    Recipe { in_item: [WOOL, DIRT], in_qty: [1, 1], n_in: 2, out: BROWN_WOOL, out_qty: 1, label: "BROWN WOOL" },
    Recipe { in_item: [WOOL, CACTUS], in_qty: [1, 1], n_in: 2, out: GREEN_WOOL, out_qty: 1, label: "GREEN WOOL" },
    Recipe { in_item: [WOOL, BRICK], in_qty: [1, 1], n_in: 2, out: RED_WOOL, out_qty: 1, label: "RED WOOL" },
    Recipe { in_item: [WOOL, COAL_ORE], in_qty: [1, 1], n_in: 2, out: BLACK_WOOL, out_qty: 1, label: "BLACK WOOL" },
];

pub fn needs_bench(i: usize) -> bool {
    !matches!(
        RECIPES[i].out,
        crate::PLANK | crate::STICK | crate::TORCH | crate::CRAFT_TABLE | crate::BONEMEAL
    )
}

pub fn can_craft(i: usize, p: &crate::save::Player) -> bool {
    let r = &RECIPES[i];
    for k in 0..r.n_in as usize {
        if p.inv[r.in_item[k] as usize] < r.in_qty[k] {
            return false;
        }
    }
    true
}

pub fn recipe_tab(i: usize) -> usize {
    match RECIPES[i].out {
        CRAFT_PICK | CRAFT_AXE | CRAFT_SHOVEL | CRAFT_SWORD | CRAFT_HELMET..=CRAFT_BOOTS | BOW
        | ARROW | FLINT_STEEL | BUCKET | FISHING_ROD => 1,
        STICK | WIRE | TORCH | RSTORCH | BONEMEAL | VOID_EYE | MAGMA_PASTE => 2,
        BREAD | BOTTLE | POTION_AWKWARD | POTION_SPEED | POTION_STRENGTH | POTION_REGEN
        | POTION_FIRE => 3,
        _ => 0,
    }
}

pub fn is_tool_recipe(out: u8) -> bool {
    matches!(out, CRAFT_PICK | CRAFT_AXE | CRAFT_SHOVEL | CRAFT_SWORD)
}
