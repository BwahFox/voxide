//! Frozen UI layout revision file format and committed revision assets.

#![allow(dead_code)]

#[path = "../../../game/src/layoutfile.rs"]
mod layoutfile;

use layoutfile::*;

static LAYOUT0: &[u8] = include_bytes!("../../../assets/layouts/LAYOUT0.DAT");
static LAYOUT1: &[u8] = include_bytes!("../../../assets/layouts/LAYOUT1.DAT");

#[test]
fn committed_layout0_is_valid_and_matches_the_090_tables() {
    assert!(validate(LAYOUT0));
    assert_eq!(id(LAYOUT0), Some(0));
    assert_eq!(tab_count(LAYOUT0, 0), 52);
    assert_eq!(tab_count(LAYOUT0, 1), 21);
    assert_eq!(tab_count(LAYOUT0, 2), 5);
    assert_eq!(tab_count(LAYOUT0, 3), 18);
    assert_eq!(&tab_items(LAYOUT0, 2)[..], &[29, 44, 43, 28, 27]);
    assert_eq!(furnace_items(LAYOUT0), &[9, 6, 40, 43, 49, 8, 4, 16]);
    assert_eq!(recipe_count(LAYOUT0), 75);
    let r = recipe_at(LAYOUT0, 0).unwrap();
    assert_eq!(r.in_item, [16, 0]);
    assert_eq!(r.in_qty, [4, 0]);
    assert_eq!(r.n_in, 1);
    assert_eq!(r.out, 93);
    assert_eq!(r.out_qty, 1);
    assert_eq!(r.tab, 0);
    assert_eq!(recipe_label(LAYOUT0, 0), Some("CRAFT TABLE"));
    // Colored wool was appended after SIGN in the blocks tab so old slots keep
    // their positions.
    let blocks = tab_items(LAYOUT0, 0);
    assert_eq!(blocks[36], 106); // SIGN
    assert_eq!(blocks[37], 107); // ORANGE_WOOL, first appended wool
    assert_eq!(*blocks.last().unwrap(), 121); // BLACK_WOOL
}

#[test]
fn committed_layout1_adds_the_vehicle_recipes() {
    assert!(validate(LAYOUT1));
    assert_eq!(id(LAYOUT1), Some(1));
    assert_eq!(recipe_count(LAYOUT1), 78);
    assert!(&tab_items(LAYOUT1, 0)[..].contains(&125));
    assert!(&tab_items(LAYOUT1, 1)[..].contains(&123));
    assert!(&tab_items(LAYOUT1, 1)[..].contains(&124));
    // Revision 0 stays frozen so old demos replay unchanged.
    assert_eq!(recipe_count(LAYOUT0), 75);
}

#[test]
fn builder_round_trips_and_rejects_corruption() {
    let mut b = Builder::new(3).unwrap();
    for tab in 0..TAB_COUNT {
        assert!(b.add_tab(tab as u8, tab as u8 + 1, &[1 + tab as u8, 5 + tab as u8]));
    }
    for tab in 0..CRAFT_TAB_COUNT {
        assert!(b.set_craft_tab(tab, tab as u8, tab as u8 + 2));
    }
    assert!(b.set_furnace(&[9, 6]));
    let rec = RecipeRec {
        in_item: [16, 0],
        in_qty: [4, 0],
        n_in: 1,
        out: 93,
        out_qty: 1,
        tab: 0,
    };
    assert!(b.add_recipe(&rec, "CRAFT TABLE"));
    let file = b.finish().unwrap();
    assert!(validate(&file));
    assert_eq!(id(&file), Some(3));
    assert_eq!(tab_items(&file, 2), &[3, 7]);
    assert_eq!(tab_tile(&file, 0), 1);
    assert_eq!(craft_tab_tile(&file, 3), 5);
    assert_eq!(furnace_items(&file), &[9, 6]);
    assert_eq!(recipe_at(&file, 0), Some(rec));
    assert_eq!(recipe_label(&file, 0), Some("CRAFT TABLE"));
    // Wrong length, bad magic, unknown id, short label (no NUL) all fail.
    assert!(!validate(&file[..FILE_LEN - 1]));
    let mut bad = file;
    bad[0] = b'X';
    assert!(!validate(&bad));
    let mut bad = file;
    bad[6] = MAX_LAYOUT_ID;
    assert!(!validate(&bad));
    let mut bad = file;
    let lp = FILE_LEN - MAX_RECIPES * LABEL_LEN;
    for x in &mut bad[lp..lp + LABEL_LEN] {
        *x = b'A';
    }
    assert!(!validate(&bad));
}
