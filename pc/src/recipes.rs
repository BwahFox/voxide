//! Crafting recipes and layout helpers backed by the shared frozen
//! `LAYOUT1.DAT` revision (`game/src/layout.rs` on PS1).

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

pub fn recipe_count() -> usize {
    crate::layout::recipe_count()
}

pub fn recipe(i: usize) -> Recipe {
    let r = crate::layout::recipe(i);
    Recipe {
        in_item: r.in_item,
        in_qty: r.in_qty,
        n_in: r.n_in,
        out: r.out,
        out_qty: r.out_qty,
        label: crate::layout::recipe_label(i),
    }
}

pub fn recipe_tab(i: usize) -> usize {
    crate::layout::recipe_tab(i)
}

pub fn needs_bench(i: usize) -> bool {
    !matches!(
        recipe(i).out,
        crate::PLANK | crate::STICK | crate::TORCH | crate::CRAFT_TABLE | crate::BONEMEAL
    )
}

pub fn can_craft(i: usize, p: &crate::save::Player) -> bool {
    let r = recipe(i);
    for k in 0..r.n_in as usize {
        if p.inv_count(r.in_item[k]) < r.in_qty[k] {
            return false;
        }
    }
    true
}

pub fn is_tool_recipe(out: u8) -> bool {
    matches!(out, CRAFT_PICK | CRAFT_AXE | CRAFT_SHOVEL | CRAFT_SWORD)
}
