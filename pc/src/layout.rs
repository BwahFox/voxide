//! Frozen UI layout revisions shared with PS1 (`assets/layouts/LAYOUT<n>.DAT`).
//!
//! Normal gameplay and new recordings use the compiled-in current revision
//! (`LAYOUT1.DAT`). Demo playback swaps in the revision named by the demo
//! header from `assets/layouts/LAYOUT<n>.DAT`, restoring the current one on
//! exit -- matching the PS1 `layout.rs` behaviour.

use crate::layoutfile::{self, RecipeRec};
use std::sync::atomic::{AtomicU8, Ordering};

/// Layout revision compiled into this build.
pub const CURRENT_ID: u8 = 1;
/// Maximum recipes a layout revision can hold.
pub const RECIPE_CAP: usize = layoutfile::MAX_RECIPES;

static BUILTIN: &[u8; layoutfile::FILE_LEN] =
    include_bytes!("../../assets/layouts/LAYOUT1.DAT");

static ID: AtomicU8 = AtomicU8::new(CURRENT_ID);
static mut ACTIVE_BUF: [u8; layoutfile::FILE_LEN] = *BUILTIN;
/// True while the active tables came from a demo's disc revision.
static mut FROM_DISC: bool = false;

const TAB_NAMES: [&str; layoutfile::TAB_COUNT] = ["BLOCKS", "ITEMS", "FOOD", "MATERIALS"];
const CRAFT_NAMES: [&str; layoutfile::CRAFT_TAB_COUNT] = ["BLOCKS", "GEAR", "ITEMS", "FOOD"];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LoadLayout {
    Ok,
    DiscMissing,
    Bad,
}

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
    // SAFETY: single-threaded game loop; writes only happen between frames
    // through load_revision()/reset().
    unsafe { &*std::ptr::addr_of!(ACTIVE_BUF) }
}

pub fn current_id() -> u8 {
    ID.load(Ordering::Relaxed)
}

/// Restore the compiled-in current revision (leaving a demo).
pub fn reset() {
    unsafe {
        ACTIVE_BUF = *BUILTIN;
        FROM_DISC = false;
    }
    ID.store(CURRENT_ID, Ordering::Relaxed);
}

/// Load a demo's frozen layout revision from `assets/layouts/LAYOUT<n>.DAT`.
pub fn load_from_assets(id: u8) -> LoadLayout {
    let Some(assets) = crate::audio::find_assets_dir() else {
        return LoadLayout::DiscMissing;
    };
    let path = assets.join("layouts").join(format!("LAYOUT{id}.DAT"));
    let Ok(bytes) = std::fs::read(&path) else {
        // Older demos may name a revision not shipped in a slim asset tree.
        return LoadLayout::Bad;
    };
    if bytes.len() != layoutfile::FILE_LEN
        || !layoutfile::validate(&bytes)
        || layoutfile::id(&bytes) != Some(id)
    {
        return LoadLayout::Bad;
    }
    unsafe {
        ACTIVE_BUF.copy_from_slice(&bytes);
        FROM_DISC = true;
    }
    ID.store(id, Ordering::Relaxed);
    LoadLayout::Ok
}

pub fn from_disc() -> bool {
    unsafe { FROM_DISC }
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
pub(crate) static LAYOUT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_layout_revision_loads() {
        let _g = LAYOUT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let b = active();
        assert!(layoutfile::validate(b));
        assert_eq!(layoutfile::id(b), Some(CURRENT_ID));
        assert_eq!(tab_name(0), "BLOCKS");
        assert!(tab_table(0).contains(&crate::DIRT));
        assert!(recipe_count() > 0);
        assert_eq!(recipe_tab(0), 0);
        assert!(!recipe_label(0).is_empty());
    }

    #[test]
    fn demo_revision_can_be_loaded_and_restored() {
        let _g = LAYOUT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        if crate::audio::find_assets_dir().is_some() {
            assert_eq!(load_from_assets(0), LoadLayout::Ok);
            assert_eq!(current_id(), 0);
            assert_eq!(layoutfile::id(active()), Some(0));
            assert!(from_disc());
            reset();
            assert_eq!(current_id(), CURRENT_ID);
            assert!(!from_disc());
        }
    }
}
