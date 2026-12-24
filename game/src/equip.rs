//! Equipment: the armour worn in four slots, the off-hand item and the weapon
//! swung at mobs, with Java's numbers (minecraft.wiki/w/Armor, /w/Damage,
//! /w/Tool). The inventory screen's player page (inv.rs) is the way in; this
//! file holds the rules so the screen stays a view.
//!
//! Armour pieces are ordinary item kinds (ARMOR0..) counted in INV like
//! everything else. Wearing one takes it out of INV and puts the kind in
//! `Player::worn`; taking it off puts it back. INV carries no per-item state,
//! so a piece taken off with wear left leaves its uses in SPARE, one worn copy
//! per kind, and the next one worn takes them back. A second worn copy of the
//! same kind is refused rather than quietly repaired.

use crate::*;

/// The weapon choices, in the order the screen lists them: bare fist, then the
/// four tool classes a mob can be hit with.
pub const WEAPONS: [u8; 5] = [TOOL_NONE, TOOL_SWORD, TOOL_AXE, TOOL_PICK, TOOL_SHOVEL];

/// Attack damage in hundredths of a point by tier (0 = no tool, 1 wood .. 4
/// diamond), per weapon in WEAPONS order. Java: fist 1; swords 4 5 6 7; axes
/// 7 9 9 9; pickaxes 2 3 4 5; shovels 2.5 3.5 4.5 5.5.
const DAMAGE100: [[i32; 5]; 5] = [
    [100, 100, 100, 100, 100],
    [100, 400, 500, 600, 700],
    [100, 700, 900, 900, 900],
    [100, 200, 300, 400, 500],
    [100, 250, 350, 450, 550],
];

/// Attack speed in tenths by tier. Java: fist 4; swords 1.6; axes 0.8 0.8 0.9
/// 1.0; pickaxes 1.2; shovels 1.
const SPEED10: [[i32; 5]; 5] = [
    [40, 40, 40, 40, 40],
    [40, 16, 16, 16, 16],
    [40, 8, 8, 9, 10],
    [40, 12, 12, 12, 12],
    [40, 10, 10, 10, 10],
];

/// The index of a tool class in WEAPONS.
#[optimize(size)]
fn weapon_index(class: u8) -> usize {
    match class {
        TOOL_SWORD => 1,
        TOOL_AXE => 2,
        TOOL_PICK => 3,
        TOOL_SHOVEL => 4,
        _ => 0,
    }
}

/// The class and tier swung at a mob: the chosen weapon while you own it,
/// else the bare fist.
#[optimize(size)]
pub fn weapon_of(_p: &Player) -> (u8, u8) {
    if crate::legacy::active() {
        return crate::legacy::weapon_of();
    }
    let (class, tier) = held_tool();
    if class == TOOL_SWORD || class == TOOL_AXE || class == TOOL_PICK || class == TOOL_SHOVEL {
        (class, tier)
    } else {
        (TOOL_NONE, 0)
    }
}

/// Base attack damage of the weapon in hand, hundredths.
#[optimize(size)]
pub fn damage100(p: &Player) -> i32 {
    let (c, t) = weapon_of(p);
    DAMAGE100[weapon_index(c)][t as usize]
}

/// Six times the cooldown in game ticks: 6 x 20 / speed, with speed in tenths.
#[optimize(size)]
pub fn six_t(p: &Player) -> i32 {
    let (c, t) = weapon_of(p);
    1200 / SPEED10[weapon_index(c)][t as usize]
}

/// The weapon's damage and speed for the screen, hundredths and tenths.
#[optimize(size)]
pub fn stats(class: u8, tier: u8) -> (i32, i32) {
    let i = weapon_index(class);
    (DAMAGE100[i][tier as usize], SPEED10[i][tier as usize])
}

/// Durability a hit costs: 1 for a sword, 2 for the tools that are not
/// weapons (minecraft.wiki/w/Durability).
#[optimize(size)]
pub fn wear_per_hit(class: u8) -> u16 {
    if class == TOOL_SWORD {
        1
    } else {
        2
    }
}

/// Kept as a no-op for old save/UI callers until they are migrated; armor
/// durability lives on the armor-slot stack now.
#[optimize(size)]
pub fn reset() {}

#[optimize(size)]
pub fn spare_get() -> [u16; ARMOR_KINDS as usize] {
    [0; ARMOR_KINDS as usize]
}

#[optimize(size)]
pub fn spare_set(_v: [u16; ARMOR_KINDS as usize]) {}

/// Wear the armour piece `kind` from the inventory. A piece already in that
/// slot goes back to the inventory first. Err is the line for the screen.
#[optimize(size)]
pub fn wear(p: &mut Player, kind: u8) -> Result<(), &'static str> {
    let Some((_t, slot)) = armor_piece(kind) else {
        return Err("NOT ARMOR");
    };
    if unsafe { STOCK.count_item(kind) } == 0 {
        return Err("YOU HAVE NONE");
    }
    if !unsafe { STOCK.armor[slot] }.is_empty() {
        take_off(p, slot)?;
    }
    // Take one matching armor piece stack out of the pack (armor is max 1).
    let mut found = None;
    unsafe {
        let mut i = 0usize;
        while i < inventory::INV_SLOTS {
            if STOCK.slots[i].item == kind && !STOCK.slots[i].is_empty() {
                found = Some(i);
                break;
            }
            i += 1;
        }
        if let Some(i) = found {
            let st = STOCK.slots[i];
            STOCK.slots[i] = inventory::ItemStack::EMPTY;
            STOCK.armor[slot] = st;
        }
    }
    Ok(())
}

/// Take the piece in `slot` off, back into the inventory; if the pack is full,
/// drop the piece on the ground rather than losing it or leaving it worn.
#[optimize(size)]
pub fn take_off(p: &mut Player, slot: usize) -> Result<(), &'static str> {
    let st = unsafe { STOCK.armor[slot] };
    if st.is_empty() {
        return Ok(());
    }
    let left = unsafe { STOCK.add_stack(st) };
    if !left.is_empty() {
        let seed = st.item as u32
            ^ ((slot as u32) << 8)
            ^ ((st.durability as u32) << 16);
        if !crate::spawn_player_drop(p, left, seed) {
            return Err("INVENTORY FULL");
        }
    }
    unsafe { STOCK.armor[slot] = inventory::ItemStack::EMPTY };
    Ok(())
}

/// Everything worn goes back to the inventory (a death keeps the inventory).
/// If the pack is full, the piece can no longer stay worn: drop it at the
/// player's feet rather than leaving it equipped through respawn.
#[optimize(size)]
pub fn take_all_off(p: &mut Player) {
    let mut s = 0;
    let mut changed = false;
    while s < 4 {
        if !unsafe { STOCK.armor[s] }.is_empty() {
            let _ = take_off(p, s);
            if unsafe { STOCK.armor[s] }.is_empty() {
                changed = true;
            }
        }
        s += 1;
    }
    if changed {
        crate::mark_world_dirty();
    }
}

/// Swap the held hotbar stack with the off-hand stack (Java's swap-hands key).
#[optimize(size)]
pub fn swap_hands(p: &mut Player) {
    let empty = unsafe { STOCK.selected_stack().is_empty() && STOCK.offhand.is_empty() };
    if empty {
        return;
    }
    unsafe {
        let held = STOCK.selected_stack();
        let off = STOCK.offhand;
        *STOCK.selected_stack_mut() = off;
        STOCK.offhand = held;
        p.selected = STOCK.selected_stack().item;
    }
    p.attack_t = 0; // switching items restarts the attack cooldown
    sfx::blip();
}

/// Keep the cached held item kind in sync (off-hand stacks die with their
/// slot now, so there is no dangling reference to clear).
#[optimize(size)]
pub fn sync(p: &mut Player) {
    p.selected = held_item();
}

// -- the figure --------------------------------------------------------------

const SKIN: (u8, u8, u8) = (196, 142, 104);
const HAIR: (u8, u8, u8) = (74, 50, 30);
const SHIRT: (u8, u8, u8) = (0, 150, 160);
const PANTS: (u8, u8, u8) = (58, 52, 140);
const SHOE: (u8, u8, u8) = (84, 84, 90);

/// A shaded armour colour: (light, mid, dark) for a tier.
#[optimize(size)]
fn metal(tier: usize) -> [(u8, u8, u8); 3] {
    if tier == 0 {
        [(226, 226, 234), (170, 170, 180), (112, 112, 124)]
    } else {
        [(170, 250, 240), (84, 214, 204), (36, 140, 140)]
    }
}

/// The player seen from the front at 2 px a model unit, 32 wide by 64 tall,
/// top-left at (x, y), with whatever armour is worn drawn over it. Flat
/// rectangles only: the sim runs behind the screen but this is a few quads.
#[inline(never)]
#[optimize(size)]
pub fn draw_figure(x: i16, y: i16, p: &Player) {
    // Bare player: head, body, two arms, two legs.
    rect(x + 8, y, 16, 16, SKIN.0, SKIN.1, SKIN.2);
    rect(x + 8, y, 16, 5, HAIR.0, HAIR.1, HAIR.2);
    rect(x + 8, y + 5, 3, 3, HAIR.0, HAIR.1, HAIR.2);
    rect(x + 21, y + 5, 3, 3, HAIR.0, HAIR.1, HAIR.2);
    rect(x + 10, y + 8, 4, 2, 240, 240, 240);
    rect(x + 18, y + 8, 4, 2, 240, 240, 240);
    rect(x + 12, y + 8, 2, 2, 70, 60, 130);
    rect(x + 18, y + 8, 2, 2, 70, 60, 130);
    rect(x + 14, y + 12, 4, 1, 150, 96, 70);
    rect(x + 8, y + 16, 16, 24, SHIRT.0, SHIRT.1, SHIRT.2);
    rect(x, y + 16, 8, 24, SHIRT.0, SHIRT.1, SHIRT.2);
    rect(x + 24, y + 16, 8, 24, SHIRT.0, SHIRT.1, SHIRT.2);
    rect(x, y + 34, 8, 6, SKIN.0, SKIN.1, SKIN.2);
    rect(x + 24, y + 34, 8, 6, SKIN.0, SKIN.1, SKIN.2);
    rect(x + 8, y + 40, 8, 24, PANTS.0, PANTS.1, PANTS.2);
    rect(x + 16, y + 40, 8, 24, PANTS.0, PANTS.1, PANTS.2);
    rect(x + 8, y + 58, 8, 6, SHOE.0, SHOE.1, SHOE.2);
    rect(x + 16, y + 58, 8, 6, SHOE.0, SHOE.1, SHOE.2);

    // Boots, leggings, chestplate, helmet: each in its tier's colours.
    let armor = unsafe { STOCK.armor };
    if let Some((t, _)) = armor_piece(armor[3].item) {
        let m = metal(t);
        rect(x + 8, y + 56, 8, 8, m[1].0, m[1].1, m[1].2);
        rect(x + 16, y + 56, 8, 8, m[1].0, m[1].1, m[1].2);
        rect(x + 8, y + 56, 8, 2, m[0].0, m[0].1, m[0].2);
        rect(x + 16, y + 56, 8, 2, m[0].0, m[0].1, m[0].2);
        rect(x + 8, y + 62, 8, 2, m[2].0, m[2].1, m[2].2);
        rect(x + 16, y + 62, 8, 2, m[2].0, m[2].1, m[2].2);
    }
    if let Some((t, _)) = armor_piece(armor[2].item) {
        let m = metal(t);
        rect(x + 8, y + 38, 16, 18, m[1].0, m[1].1, m[1].2);
        rect(x + 8, y + 38, 16, 2, m[0].0, m[0].1, m[0].2);
        rect(x + 15, y + 40, 2, 16, m[2].0, m[2].1, m[2].2);
        rect(x + 8, y + 54, 16, 2, m[2].0, m[2].1, m[2].2);
    }
    if let Some((t, _)) = armor_piece(armor[1].item) {
        let m = metal(t);
        rect(x + 8, y + 16, 16, 22, m[1].0, m[1].1, m[1].2);
        rect(x, y + 16, 8, 10, m[1].0, m[1].1, m[1].2);
        rect(x + 24, y + 16, 8, 10, m[1].0, m[1].1, m[1].2);
        rect(x + 8, y + 16, 16, 2, m[0].0, m[0].1, m[0].2);
        rect(x, y + 16, 8, 2, m[0].0, m[0].1, m[0].2);
        rect(x + 24, y + 16, 8, 2, m[0].0, m[0].1, m[0].2);
        rect(x + 15, y + 18, 2, 18, m[2].0, m[2].1, m[2].2);
        rect(x + 8, y + 36, 16, 2, m[2].0, m[2].1, m[2].2);
    }
    if let Some((t, _)) = armor_piece(armor[0].item) {
        let m = metal(t);
        // The dome and the cheek guards; the eyes stay in the opening.
        rect(x + 7, y - 1, 18, 8, m[1].0, m[1].1, m[1].2);
        rect(x + 7, y - 1, 18, 2, m[0].0, m[0].1, m[0].2);
        rect(x + 7, y + 7, 4, 9, m[1].0, m[1].1, m[1].2);
        rect(x + 21, y + 7, 4, 9, m[1].0, m[1].1, m[1].2);
        rect(x + 7, y + 14, 18, 2, m[2].0, m[2].1, m[2].2);
        rect(x + 7, y + 6, 18, 1, m[2].0, m[2].1, m[2].2);
    }
}
