//! Frozen UI layout revisions shared with PS1 (`assets/layouts/LAYOUT1.DAT`).
//!
//! The PC port currently compiles in the current revision; demo playback will
//! load a demo's named revision from `assets/layouts/LAYOUT<n>.DAT` when the
//! VXDM support lands. Recipe/catalogue/furnace tables all read through here so
//! PC and PS1 stay in lock-step.

use crate::layoutfile::{self, RecipeRec};

/// Layout revision compiled into this build.
pub const CURRENT_ID: u8 = 1;
/// Maximum recipes a layout revision can hold.
pub const RECIPE_CAP: usize = layoutfile::MAX_RECIPES;

static BUILTIN: &[u8; layoutfile::FILE_LEN] =
    include_bytes!("../../assets/layouts/LAYOUT1.DAT");

const TAB_NAMES: [&str; layoutfile::TAB_COUNT] = ["BLOCKS", "ITEMS", "FOOD", "MATERIALS"];
const CRAFT_NAMES: [&str; layoutfile::CRAFT_TAB_COUNT] = ["BLOCKS", "GEAR", "ITEMS", "FOOD"];

/// One crafting recipe decoded from the active layout revision.
#[derive(Copy, Clone)]
pub struct Recipe {
    pub in_item: [u8; 2],
    pub in_qty: [u16; 2],
    pub n_in: u8,
    pub out: u8,
    pub out_qty: u16,
}

impl Recipe {
    const EMPTY: Recipe = Recipe {
        in_item: [0; 2],
        in_qty: [0; 2],
        n_in: 0,
        out: 0,
        out_qty: 0,
    };

    fn from_rec(r: RecipeRec) -> Self {
        Recipe {
            in_item: r.in_item,
            in_qty: r.in_qty,
            n_in: r.n_in,
            out: r.out,
            out_qty: r.out_qty,
        }
    }
}

pub fn active() -> &'static [u8] {
    &BUILTIN[..]
}

pub fn current_id() -> u8 {
    CURRENT_ID
}

pub fn tab_table(tab: usize) -> &'static [u8] {
    layoutfile::tab_items(active(), tab)
}

pub fn tab_tiles() -> [u8; layoutfile::TAB_COUNT] {
    let buf = active();
    let mut out = [0u8; layoutfile::TAB_COUNT];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = layoutfile::tab_tile(buf, i);
    }
    out
}

pub fn tab_name(tab: usize) -> &'static str {
    let k = layoutfile::tab_kind(active(), tab) as usize;
    TAB_NAMES[k.min(TAB_NAMES.len() - 1)]
}

pub fn craft_tabs() -> [u8; layoutfile::CRAFT_TAB_COUNT] {
    let buf = active();
    let mut out = [0u8; layoutfile::CRAFT_TAB_COUNT];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = layoutfile::craft_tab_tile(buf, i);
    }
    out
}

pub fn craft_tab_name(tab: usize) -> &'static str {
    let k = layoutfile::craft_tab_kind(active(), tab) as usize;
    CRAFT_NAMES[k.min(CRAFT_NAMES.len() - 1)]
}

pub fn furnace_items() -> &'static [u8] {
    layoutfile::furnace_items(active())
}

pub fn recipe_count() -> usize {
    layoutfile::recipe_count(active())
}

pub fn recipe(i: usize) -> Recipe {
    match layoutfile::recipe_at(active(), i) {
        Some(r) => Recipe::from_rec(r),
        None => Recipe::EMPTY,
    }
}

pub fn recipe_label(i: usize) -> &'static str {
    layoutfile::recipe_label(active(), i).unwrap_or("RECIPE")
}

pub fn recipe_tab(i: usize) -> usize {
    layoutfile::recipe_at(active(), i)
        .map(|r| r.tab as usize)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_layout_revision_loads() {
        let b = active();
        assert!(layoutfile::validate(b));
        assert_eq!(layoutfile::id(b), Some(CURRENT_ID));
        assert_eq!(tab_name(0), "BLOCKS");
        assert!(tab_table(0).contains(&crate::DIRT));
        assert!(recipe_count() > 0);
        assert_eq!(recipe_tab(0), 0);
        assert!(!recipe_label(0).is_empty());
    }
}
