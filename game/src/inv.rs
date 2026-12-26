//! Slot-based inventory, player, chest and furnace screens for the real
//! SlotInventory model (`docs/SLOT-INVENTORY.md`).
//!
//! The player owns 36 real stacks (9 hotbar at slots 0..9, 27 storage at
//! 9..36), four armor stacks, an off-hand stack and a selected hotbar slot.
//! Creative still uses the sorted tabbed catalogue; survival opens the real
//! storage grid. The carry hand preserves stack count and durability.

use crate::inventory::{self, ItemStack};
use crate::*;

const CURSOR: (u8, u8, u8) = (0xFF, 0xE0, 0x40);
const LABEL: (u8, u8, u8) = (0xE0, 0xE0, 0xE0);
const GREY: (u8, u8, u8) = (0xA8, 0xA8, 0xA8);
const SLOT: i16 = 18;
const COLS: usize = 9;
const GRID_X: i16 = HOTBAR_X0;
const GRID_Y: i16 = 53;
const HOT_ROW: usize = 3; // storage page: row 0..2 main, row 3 hotbar

/// Where the hand's stack came from (CIRCLE drops the carried stack).
#[derive(Copy, Clone)]
enum Src {
    None,
    Stock(usize),
    Armor(usize),
    Offhand,
    Grid(usize),
    Chest(usize),
    FurnIn,
    FurnFuel,
    FurnOut,
    Result,
    Catalogue(u8),
}

static mut PAGE: u8 = 0; // 0 storage, 1 player, 2.. creative catalogue tabs
static mut CAT_PAGE: usize = 0;
static mut CUR_X: usize = 0;
static mut CUR_Y: usize = 0;
static mut CARRY: ItemStack = ItemStack::EMPTY;
static mut CARRY_FROM: Src = Src::None;
static mut OPEN_IDX: usize = 0;
static mut NAV_T: [u16; 4] = [0; 4];
static mut HOLD_T: u16 = 0;
static mut ONESHOT: bool = false;

// -- drawing primitives shared with craft/controls ---------------------------------

#[inline(never)]
#[optimize(size)]
pub fn panel(x: i16, y: i16, w: i16, h: i16) {
    rect(x, y, w, h, 0, 0, 0);
    rect(x + 1, y + 1, w - 2, h - 2, 0xC6, 0xC6, 0xC6);
    rect(x + 1, y + 1, w - 3, 1, 0xFF, 0xFF, 0xFF);
    rect(x + 1, y + 1, 1, h - 3, 0xFF, 0xFF, 0xFF);
    rect(x + 2, y + h - 2, w - 3, 1, 0x55, 0x55, 0x55);
    rect(x + w - 2, y + 2, 1, h - 3, 0x55, 0x55, 0x55);
}

#[inline(never)]
#[optimize(size)]
pub fn slot(x: i16, y: i16) {
    rect(x, y, 17, 17, 30, 30, 36);
    rect(x + 1, y + 1, 16, 16, 96, 96, 106);
    rect(x + 1, y + 1, 15, 15, 54, 54, 62);
}

#[inline(never)]
#[optimize(size)]
pub fn frame(x: i16, y: i16, c: (u8, u8, u8)) {
    rect(x - 2, y - 2, 22, 2, c.0, c.1, c.2);
    rect(x - 2, y + 18, 22, 2, c.0, c.1, c.2);
    rect(x - 2, y, 2, 18, c.0, c.1, c.2);
    rect(x + 18, y, 2, 18, c.0, c.1, c.2);
}

#[inline(never)]
#[optimize(size)]
pub fn tabs(font: &FontAtlas, y: i16, tiles: &[u8], sel: usize) {
    let n = tiles.len() as i16;
    let total = n * 24 - 2;
    let x0 = (SCREEN_W as i16 - total) / 2;
    ui_badge(font, x0 - 26, y + 7, "L1", PS_KEY);
    let mut i = 0;
    while i < tiles.len() {
        let x = x0 + i as i16 * 24;
        if i == sel {
            rect(x, y - 2, 22, 22, 0, 0, 0);
            rect(x + 1, y - 1, 20, 20, 0xE6, 0xE6, 0xE6);
            draw_tile(x + 3, y + 1, tiles[i], (128, 128, 128));
        } else {
            rect(x, y, 22, 20, 0, 0, 0);
            rect(x + 1, y + 1, 20, 18, 0x8B, 0x8B, 0x8B);
            draw_tile(x + 3, y + 2, tiles[i], (70, 70, 70));
        }
        i += 1;
    }
    ui_badge(font, x0 + total + 5, y + 7, "R1", PS_KEY);
}

#[inline(never)]
pub fn number(v: u16, buf: &mut [u8; 5]) -> &str {
    psx_math::fmt::u32_dec(&mut buf[..], u32::from(v))
}

#[inline(never)]
#[optimize(size)]
fn draw_stack(x: i16, y: i16, st: ItemStack, creative: bool) {
    if st.is_empty() {
        return;
    }
    draw_icon(x + 1, y + 1, st.item, 128);
    if st.count != 1 && !creative {
        draw_count(x, y, st.count as u16);
    }
    let max = inventory::item_max_durability(st.item);
    if max > 0 && st.durability > 0 && st.durability < max && !creative {
        let left = st.durability as i32;
        let m = max as i32;
        let w = (14 * left / m).max(1) as i16;
        let g = (255 * left / m) as u8;
        rect(x + 2, y + 13, 14, 2, 0, 0, 0);
        rect(x + 2, y + 13, w, 1, 255 - g, g, 0);
    }
}

#[inline(never)]
#[optimize(size)]
fn draw_hand_at(x: i16, y: i16) {
    let st = unsafe { CARRY };
    if st.is_empty() {
        return;
    }
    draw_stack(x + 1, y + 1, st, crate::mode::creative());
}

/// The one-line prompt at the bottom of a slot screen.
#[inline(never)]
#[optimize(size)]
fn prompt_line(font: &FontAtlas, text: &str) {
    ui_text(font, 16, 194, text, GREY);
}

#[inline(never)]
#[optimize(size)]
fn slot_prompt(font: &FontAtlas) {
    let text = if unsafe { CARRY.is_empty() } {
        "X TAKE  [] HALF  /\\ QUICK  O BACK"
    } else {
        "X PLACE [] ONE   /\\ QUICK  O DROP"
    };
    prompt_line(font, text);
}

#[inline(never)]
#[optimize(size)]
fn catalogue_prompt(font: &FontAtlas) {
    let text = if unsafe { CARRY.is_empty() } {
        "X TAKE  /\\ ADD  O BACK"
    } else {
        "X TAKE  /\\ ADD  O DROP"
    };
    prompt_line(font, text);
}

// -- carry helpers ------------------------------------------------------------------

#[inline(never)]
#[optimize(size)]
fn get_src(src: Src) -> ItemStack {
    unsafe {
        match src {
            Src::Stock(i) if i < inventory::INV_SLOTS => STOCK.slots[i],
            Src::Armor(i) if i < inventory::ARMOR_SLOTS => STOCK.armor[i],
            Src::Offhand => STOCK.offhand,
            Src::Grid(i) if i < 4 => {
                let k = grid::kind(i);
                let n = grid::count(i);
                if k == AIR || n == 0 {
                    ItemStack::EMPTY
                } else {
                    ItemStack::new(k, n.min(64) as u8)
                }
            }
            Src::Chest(s) if s < inventory::CHEST_SLOTS => CHEST_INV[OPEN_IDX][s],
            Src::FurnIn => {
                let k = FURN_IN[OPEN_IDX];
                let n = FURN_IN_N[OPEN_IDX];
                if k == AIR || n == 0 {
                    ItemStack::EMPTY
                } else {
                    ItemStack::new(k, n.min(64) as u8)
                }
            }
            Src::FurnOut => {
                let k = FURN_OUT[OPEN_IDX];
                let n = FURN_OUT_N[OPEN_IDX];
                if k == AIR || n == 0 {
                    ItemStack::EMPTY
                } else {
                    ItemStack::new(k, n.min(64) as u8)
                }
            }
            _ => ItemStack::EMPTY,
        }
    }
}

#[inline(never)]
#[optimize(size)]
fn set_src(src: Src, st: ItemStack) {
    unsafe {
        match src {
            Src::Stock(i) if i < inventory::INV_SLOTS => STOCK.slots[i] = st,
            Src::Armor(i) if i < inventory::ARMOR_SLOTS => STOCK.armor[i] = st,
            Src::Offhand => STOCK.offhand = st,
            Src::Grid(i) if i < 4 => {
                if st.is_empty() {
                    let _ = grid::take_cell(i);
                } else {
                    let _ = grid::take_cell(i);
                    let _ = grid::place_cell(i, st.item, st.count as u16);
                }
            }
            Src::Chest(s) if s < inventory::CHEST_SLOTS => CHEST_INV[OPEN_IDX][s] = st,
            Src::FurnIn => {
                if st.is_empty() {
                    FURN_IN[OPEN_IDX] = AIR;
                    FURN_IN_N[OPEN_IDX] = 0;
                    FURN_PROG[OPEN_IDX] = 0;
                } else {
                    FURN_IN[OPEN_IDX] = st.item;
                    FURN_IN_N[OPEN_IDX] = st.count as u16;
                }
            }
            Src::FurnOut => {
                if st.is_empty() {
                    FURN_OUT[OPEN_IDX] = AIR;
                    FURN_OUT_N[OPEN_IDX] = 0;
                } else {
                    FURN_OUT[OPEN_IDX] = st.item;
                    FURN_OUT_N[OPEN_IDX] = st.count as u16;
                }
            }
            _ => {}
        }
    }
}

#[inline(never)]
#[optimize(size)]
fn clear_carry() {
    unsafe {
        CARRY = ItemStack::EMPTY;
        CARRY_FROM = Src::None;
    }
}

/// Drop the carried stack into the world in front of the player. If the drop
/// pool is full, put it back so it is not lost.
#[inline(never)]
#[optimize(size)]
fn drop_carry(player: &Player) -> bool {
    let st = unsafe { CARRY };
    if st.is_empty() {
        return false;
    }
    let seed = st.item as u32
        ^ ((st.count as u32) << 8)
        ^ ((st.durability as u32) << 16);
    if crate::spawn_player_drop(player, st, seed) {
        clear_carry();
        crate::mark_world_dirty();
        true
    } else {
        let _ = return_carry();
        false
    }
}

/// Put the carried stack back where it came from (or into the pack). Returns
/// false only if there is nowhere to put any of it.
#[inline(never)]
#[optimize(size)]
fn return_carry() -> bool {
    let st = unsafe { CARRY };
    if st.is_empty() {
        return true;
    }
    let from = unsafe { CARRY_FROM };
    if let Src::Catalogue(_) = from {
        clear_carry();
        return true;
    }
    // Try the exact source slot first when it is empty or matching.
    let cur = get_src(from);
    if cur.is_empty() && !matches!(from, Src::Result | Src::FurnFuel | Src::None) {
        set_src(from, st);
        clear_carry();
        return true;
    }
    let left = unsafe { STOCK.add_stack(st) };
    if left.is_empty() {
        clear_carry();
        true
    } else {
        unsafe { CARRY = left };
        false
    }
}

#[inline(never)]
#[optimize(size)]
fn cross_slot(src: Src) {
    let mut slot = get_src(src);
    let carry = unsafe { CARRY };
    if carry.is_empty() {
        if !slot.is_empty() {
            if matches!(src, Src::Chest(_)) && slot.count > inventory::MAX_STACK {
                // Split a double stack: hand gets one normal 64 stack, the
                // remainder stays in the chest slot.
                let take = ItemStack::new(slot.item, inventory::MAX_STACK);
                slot.count -= inventory::MAX_STACK;
                set_src(src, slot);
                unsafe {
                    CARRY = take;
                    CARRY_FROM = src;
                }
            } else {
                unsafe {
                    CARRY = slot;
                    CARRY_FROM = src;
                }
                set_src(src, ItemStack::EMPTY);
            }
            sfx::blip();
        }
        return;
    }
    if slot.is_empty() {
        set_src(src, carry);
        clear_carry();
    } else if slot.matches(&carry) && inventory::item_max_stack(slot.item) > 1 {
        let cap = if matches!(src, Src::Chest(_)) {
            inventory::CHEST_STACK
        } else {
            inventory::MAX_STACK
        };
        let room = (cap as u16).saturating_sub(slot.count as u16);
        let add = (carry.count as u16).min(room) as u8;
        if add > 0 {
            slot.count += add;
            set_src(src, slot);
            if add == carry.count {
                clear_carry();
            } else {
                unsafe { CARRY.count -= add };
            }
        }
    } else if matches!(src, Src::Chest(_)) && slot.count > inventory::MAX_STACK {
        // A big chest stack cannot be carried whole; merge or empty its
        // neighbours first (a same-kind hand merged above).
        sfx::blip();
        return;
    } else {
        set_src(src, carry);
        unsafe {
            CARRY = slot;
            CARRY_FROM = src;
        }
    }
    sfx::blip();
}

#[inline(never)]
#[optimize(size)]
fn square_slot(src: Src, one: bool) {
    let mut slot = get_src(src);
    let carry = unsafe { CARRY };
    if one {
        if !carry.is_empty() && (slot.is_empty() || slot.matches(&carry)) {
            let item = if slot.is_empty() { carry.item } else { slot.item };
            let max = if matches!(src, Src::Chest(_)) && inventory::item_max_stack(item) > 1 {
                inventory::CHEST_STACK
            } else {
                inventory::item_max_stack(item)
            } as u16;
            let room = max.saturating_sub(slot.count as u16);
            if room > 0 {
                if slot.is_empty() {
                    slot = ItemStack { item: carry.item, count: 1, durability: carry.durability };
                } else {
                    slot.count += 1;
                }
                set_src(src, slot);
                let left = carry.count - 1;
                if left == 0 {
                    clear_carry();
                } else {
                    unsafe { CARRY.count = left };
                }
                sfx::blip();
            }
        }
        return;
    }
    if carry.is_empty() {
        if !slot.is_empty() {
            let out = slot.split_half();
            set_src(src, slot);
            unsafe {
                CARRY = out;
                CARRY_FROM = src;
            }
            sfx::blip();
        }
    } else {
        square_slot(src, true);
    }
}

#[inline(never)]
#[optimize(size)]
fn triangle_storage(slot_idx: usize) {
    unsafe {
        let st = STOCK.slots[slot_idx];
        if st.is_empty() {
            return;
        }
        STOCK.slots[slot_idx] = ItemStack::EMPTY;
        let (lo, hi) = if slot_idx < HOTBAR_VIS {
            (HOTBAR_VIS, inventory::INV_SLOTS)
        } else {
            (0, HOTBAR_VIS)
        };
        let left = inventory::add_stack_to_slots(&mut STOCK.slots[lo..hi], st);
        if !left.is_empty() {
            STOCK.slots[slot_idx] = left;
        }
        crate::mark_world_dirty();
        sfx::blip();
    }
}

// -- inventory open/reset and navigation ---------------------------------------------

fn page_count() -> usize {
    if crate::mode::creative() {
        2 + crate::layoutfile::TAB_COUNT
    } else {
        2
    }
}

#[inline(never)]
#[optimize(size)]
pub fn hotbar_slot_of(item: u8) -> Option<usize> {
    unsafe {
        let mut i = 0;
        while i < HOTBAR_VIS {
            if STOCK.slots[i].item == item && !STOCK.slots[i].is_empty() {
                return Some(i);
            }
            i += 1;
        }
    }
    None
}

#[inline(never)]
#[optimize(size)]
pub fn is_material(item: u8) -> bool {
    crate::layout::tab_table(crate::layoutfile::TAB_COUNT - 1).contains(&item)
}

#[inline(never)]
#[optimize(size)]
pub fn stock_creative() {
    crate::mode::set_creative_inv(true);
}

#[inline(never)]
#[optimize(size)]
pub fn inventory_open(_selected: u8) {
    if crate::legacy::active() {
        crate::legacy::inventory_open(_selected);
        return;
    }
    unsafe {
        PAGE = 0;
        CAT_PAGE = 0;
        CUR_X = 0;
        CUR_Y = 0;
        NAV_T = [0; 4];
        HOLD_T = 0;
    }
    clear_carry();
}

#[inline(never)]
#[optimize(size)]
pub fn inventory_open_grid() {
    unsafe {
        PAGE = 1;
        CUR_X = 7;
        CUR_Y = 0;
        NAV_T = [0; 4];
    }
    clear_carry();
}

#[inline(never)]
#[optimize(size)]
pub fn container_open(idx: usize) {
    unsafe {
        OPEN_IDX = idx;
        CUR_X = 0;
        CUR_Y = 0;
        NAV_T = [0; 4];
        HOLD_T = 0;
    }
    clear_carry();
}

#[inline(never)]
#[optimize(size)]
pub fn circle_held(menu: u8, player: &Player) -> bool {
    if !(menu == 2 || menu == 3) || unsafe { CARRY.is_empty() } {
        return false;
    }
    let _ = drop_carry(player);
    sfx::blip();
    true
}

// -- slot location maps ---------------------------------------------------------------

#[inline(never)]
#[optimize(size)]
fn storage_loc(cx: usize, cy: usize) -> Option<Src> {
    if cx >= COLS {
        return None;
    }
    if cy < 3 {
        Some(Src::Stock(9 + cy * COLS + cx))
    } else if cy == HOT_ROW {
        Some(Src::Stock(cx))
    } else {
        None
    }
}

#[inline(never)]
#[optimize(size)]
fn player_loc(cx: usize, cy: usize) -> Option<Src> {
    if cy == 0 && cx < 4 {
        Some(Src::Armor(cx))
    } else if cy == 0 && cx == 4 {
        Some(Src::Offhand)
    } else if cy == 0 && cx == 6 {
        Some(Src::Result)
    } else if cx >= 7 && cx <= 8 && cy <= 1 {
        Some(Src::Grid(cy * 2 + (cx - 7)))
    } else {
        None
    }
}

#[inline(never)]
#[optimize(size)]
fn catalogue_loc(cx: usize, cy: usize) -> Option<Src> {
    if cx >= COLS || cy >= 4 {
        return None;
    }
    let tab = unsafe { PAGE as usize - 2 };
    let table = crate::layout::tab_table(tab);
    let index = unsafe { CAT_PAGE } * 36 + cy * COLS + cx;
    if index < table.len() {
        Some(Src::Catalogue(table[index]))
    } else {
        None
    }
}

#[inline(never)]
#[optimize(size)]
fn inv_loc(cx: usize, cy: usize) -> Option<Src> {
    let page = unsafe { PAGE };
    match page {
        0 => storage_loc(cx, cy),
        1 => player_loc(cx, cy),
        _ if page >= 2 => catalogue_loc(cx, cy),
        _ => None,
    }
}

#[inline(never)]
#[optimize(size)]
fn chest_loc(cx: usize, cy: usize) -> Option<Src> {
    if cx >= COLS {
        return None;
    }
    if cy < 3 {
        Some(Src::Chest(cy * COLS + cx))
    } else if cy < 6 {
        Some(Src::Stock(9 + (cy - 3) * COLS + cx))
    } else if cy == 6 {
        Some(Src::Stock(cx))
    } else {
        None
    }
}

#[inline(never)]
#[optimize(size)]
fn furn_loc(cx: usize, cy: usize) -> Option<Src> {
    if cy == 0 {
        match cx {
            2 => Some(Src::FurnIn),
            4 => Some(Src::FurnFuel),
            6 => Some(Src::FurnOut),
            _ => None,
        }
    } else if cx < COLS && (1..=3).contains(&cy) {
        Some(Src::Stock(9 + (cy - 1) * COLS + cx))
    } else if cy == 4 && cx < COLS {
        Some(Src::Stock(cx))
    } else {
        None
    }
}

#[inline(never)]
#[optimize(size)]
fn nav_step(pad: ButtonState, d: usize) -> bool {
    let dirs = [button::UP, button::DOWN, button::LEFT, button::RIGHT];
    let held = pad.is_held(dirs[d]);
    unsafe {
        if !held {
            NAV_T[d] = 0;
            false
        } else {
            let t = NAV_T[d];
            if t < 60000 {
                NAV_T[d] = t + 1;
            }
            t == 0 || (t >= 8 && (t - 8) % 3 == 0)
        }
    }
}

#[inline(never)]
#[optimize(size)]
fn nav_dirs(pad: ButtonState) -> (i32, i32, bool) {
    let mut dx = 0;
    let mut dy = 0;
    let mut any = false;
    if nav_step(pad, 0) {
        dy = -1;
        any = true;
    }
    if nav_step(pad, 1) {
        dy = 1;
        any = true;
    }
    if nav_step(pad, 2) {
        dx = -1;
        any = true;
    }
    if nav_step(pad, 3) {
        dx = 1;
        any = true;
    }
    (dx, dy, any)
}

#[inline(never)]
#[optimize(size)]
fn move_cursor<F: Fn(usize, usize) -> Option<Src>>(loc: F, dx: i32, dy: i32, rows: usize) {
    unsafe {
        let mut cx = CUR_X as i32;
        let mut cy = CUR_Y as i32;
        let mut tries = 0;
        while tries < COLS * rows {
            cx = (cx + dx + COLS as i32) % COLS as i32;
            cy = (cy + dy + rows as i32) % rows as i32;
            if loc(cx as usize, cy as usize).is_some() {
                CUR_X = cx as usize;
                CUR_Y = cy as usize;
                return;
            }
            tries += 1;
        }
    }
}

fn is_fuel(item: u8) -> bool {
    fuel_smelts(item) > 0
}

#[inline(never)]
#[optimize(size)]
fn deposit_fuel(one: bool) {
    let carry = unsafe { CARRY };
    if carry.is_empty() || !is_fuel(carry.item) {
        return;
    }
    if unsafe { FURN_FUEL[OPEN_IDX] > 0 && FURN_FUEL_KIND[OPEN_IDX] != carry.item } {
        sfx::blip();
        return;
    }
    let f = fuel_smelts(carry.item);
    let n = if one { 1 } else { carry.count as u16 };
    unsafe {
        if FURN_FUEL[OPEN_IDX] == 0 {
            FURN_FUEL_KIND[OPEN_IDX] = carry.item;
        }
        FURN_FUEL[OPEN_IDX] = FURN_FUEL[OPEN_IDX].saturating_add(f.saturating_mul(n));
        let left = carry.count as u16 - n;
        if left == 0 {
            clear_carry();
        } else {
            CARRY.count = left as u8;
        }
    }
    crate::mark_world_dirty();
    sfx::blip();
}

/// Take the furnace's remaining fuel back into the hand as its fuel item.
/// A partial item rounds up to one (so a single burning coal can always be
/// recovered); `half` takes half the resulting stack rounded up.
#[inline(never)]
#[optimize(size)]
fn withdraw_fuel(half: bool) {
    unsafe {
        let fuel = FURN_FUEL[OPEN_IDX];
        if fuel == 0 {
            return;
        }
        let kind = FURN_FUEL_KIND[OPEN_IDX];
        let unit = fuel_smelts(kind).max(1);
        let total = ((fuel as u32 + unit as u32 - 1) / unit as u32).min(64) as u16;
        let take = if half { (total + 1) / 2 } else { total };
        let taken_fuel = take.saturating_mul(unit);
        if taken_fuel >= fuel {
            FURN_FUEL[OPEN_IDX] = 0;
            FURN_FUEL_KIND[OPEN_IDX] = COAL_ORE;
            FURN_PROG[OPEN_IDX] = 0;
        } else {
            FURN_FUEL[OPEN_IDX] = fuel - taken_fuel;
        }
        CARRY = ItemStack::new(kind, take as u8);
        CARRY_FROM = Src::FurnFuel;
    }
    crate::mark_world_dirty();
    sfx::blip();
}

#[cfg(not(target_arch = "mips"))]
pub(crate) fn agent_ui_state() -> (u8, u8, u8, crate::inventory::ItemStack) {
    unsafe { (PAGE, CUR_X as u8, CUR_Y as u8, CARRY) }
}

// -- PC mouse hover helpers -------------------------------------------------------------
#[cfg(not(target_arch = "mips"))]
fn mouse_inv_hover(ui: crate::UiMouse) -> Option<(usize, usize)> {
    let (mx, my) = ui.logical()?;
    let page = unsafe { PAGE };
    let rows = if page == 1 { 2 } else { 4 };
    if mx < GRID_X || my < GRID_Y {
        return None;
    }
    let cx = ((mx - GRID_X) / SLOT) as usize;
    let cy = ((my - GRID_Y) / SLOT) as usize;
    if cx >= COLS || cy >= rows {
        return None;
    }
    let ok = match page {
        0 => storage_loc(cx, cy).is_some(),
        1 => player_loc(cx, cy).is_some(),
        _ => catalogue_loc(cx, cy).is_some(),
    };
    if ok { Some((cx, cy)) } else { None }
}

#[cfg(not(target_arch = "mips"))]
fn mouse_chest_hover(ui: crate::UiMouse) -> Option<(usize, usize)> {
    let (mx, my) = ui.logical()?;
    const CHEST_Y: i16 = 40;
    const MAIN_Y: i16 = 110;
    const HOT_Y: i16 = 174;
    if mx < GRID_X {
        return None;
    }
    let cx = ((mx - GRID_X) / SLOT) as usize;
    if cx >= COLS {
        return None;
    }
    let mut cy = 0usize;
    while cy < 7 {
        let y = if cy < 3 {
            CHEST_Y + cy as i16 * SLOT
        } else if cy < 6 {
            MAIN_Y + (cy as i16 - 3) * SLOT
        } else {
            HOT_Y
        };
        if my >= y && my < y + SLOT && chest_loc(cx, cy).is_some() {
            return Some((cx, cy));
        }
        cy += 1;
    }
    None
}

#[cfg(not(target_arch = "mips"))]
fn mouse_furn_hover(ui: crate::UiMouse) -> Option<(usize, usize)> {
    let (mx, my) = ui.logical()?;
    const TOP_Y: i16 = 48;
    const MAIN_Y: i16 = 94;
    const HOT_Y: i16 = 154;
    if mx < GRID_X {
        return None;
    }
    let cx = ((mx - GRID_X) / SLOT) as usize;
    if cx >= COLS {
        return None;
    }
    let mut cy = 0usize;
    while cy < 5 {
        let y = if cy == 0 {
            TOP_Y
        } else if cy <= 3 {
            MAIN_Y + (cy as i16 - 1) * SLOT
        } else {
            HOT_Y
        };
        if my >= y && my < y + SLOT && furn_loc(cx, cy).is_some() {
            return Some((cx, cy));
        }
        cy += 1;
    }
    None
}

// -- inventory input --------------------------------------------------------------------

#[inline(never)]
#[optimize(size)]
fn sort_hotbar() {
    unsafe {
        let sel_item = STOCK.selected_stack().item;
        let mut a = 0usize;
        while a < HOTBAR_VIS {
            let mut b = a + 1;
            while b < HOTBAR_VIS {
                let ka = STOCK.slots[a];
                let kb = STOCK.slots[b];
                let swap = if ka.is_empty() {
                    !kb.is_empty()
                } else if kb.is_empty() {
                    false
                } else {
                    block_name(kb.item).as_bytes() < block_name(ka.item).as_bytes()
                };
                if swap {
                    STOCK.slots.swap(a, b);
                }
                b += 1;
            }
            a += 1;
        }
        if sel_item != AIR {
            let mut i = 0usize;
            while i < HOTBAR_VIS {
                if STOCK.slots[i].item == sel_item {
                    STOCK.set_selected(i);
                    break;
                }
                i += 1;
            }
        }
    }
    crate::mark_world_dirty();
    sfx::blip();
}

#[inline(never)]
#[optimize(size)]
pub fn inventory_input(pad: ButtonState, previous: ButtonState, player: &mut Player) -> bool {
    if crate::legacy::active() {
        return crate::legacy::inventory_input(pad, previous, player);
    }
    #[cfg(not(target_arch = "mips"))]
    let (ui_left, ui_right, ui_wheel, ui_right_outside) = {
        let ui = crate::ui_mouse();
        let hover = mouse_inv_hover(ui);
        if let Some((cx, cy)) = hover {
            if ui.moved || ui.left || ui.right {
                unsafe {
                    CUR_X = cx;
                    CUR_Y = cy;
                }
            }
        }
        (
            ui.left && hover.is_some(),
            ui.right && hover.is_some(),
            ui.wheel,
            ui.right && hover.is_none() && unsafe { CARRY.is_empty() },
        )
    };
    #[cfg(target_arch = "mips")]
    let (ui_left, ui_right, ui_wheel, ui_right_outside) = (false, false, 0i32, false);
    let pressed = |b: u16| {
        pad.pressed_since(previous, b)
            || (b == button::CROSS && ui_left)
            || (b == button::SQUARE && ui_right)
            || (b == button::CIRCLE && ui_right_outside)
    };
    let pgs = page_count();
    let (dx, dy, moved) = nav_dirs(pad);
    unsafe {
        if ui_wheel != 0 {
            let delta = if ui_wheel > 0 { pgs - 1 } else { 1 };
            PAGE = ((PAGE as usize + delta) % pgs) as u8;
            CAT_PAGE = 0;
            CUR_X = 0;
            CUR_Y = 0;
            NAV_T = [0; 4];
            sfx::blip();
            return false;
        }
        if pressed(button::CIRCLE) {
            if !CARRY.is_empty() {
                let _ = drop_carry(player);
                sfx::blip();
                return false;
            }
            return true;
        }
        if pressed(button::L1) || pressed(button::R1) {
            let delta = if pressed(button::R1) { 1usize } else { pgs - 1 };
            PAGE = ((PAGE as usize + delta) % pgs) as u8;
            CAT_PAGE = 0;
            CUR_X = 0;
            CUR_Y = 0;
            NAV_T = [0; 4];
            sfx::blip();
            return false;
        }
        if PAGE >= 2 && (pressed(button::L2) || pressed(button::R2)) {
            let tab = PAGE as usize - 2;
            let n = crate::layout::tab_table(tab).len();
            let np = if n == 0 { 1 } else { (n + 35) / 36 };
            CAT_PAGE = if pressed(button::R2) {
                (CAT_PAGE + 1) % np
            } else {
                (CAT_PAGE + np - 1) % np
            };
            sfx::blip();
            return false;
        }
        if pressed(button::L3) {
            sort_hotbar();
            return false;
        }
        if moved {
            match PAGE {
                0 => move_cursor(storage_loc, dx, dy, 4),
                1 => move_cursor(player_loc, dx, dy, 2),
                _ => move_cursor(catalogue_loc, dx, dy, 4),
            }
            sfx::blip();
            return false;
        }
    }
    let loc = match unsafe { PAGE } {
        0 => storage_loc(unsafe { CUR_X }, unsafe { CUR_Y }),
        1 => player_loc(unsafe { CUR_X }, unsafe { CUR_Y }),
        _ => catalogue_loc(unsafe { CUR_X }, unsafe { CUR_Y }),
    };
    let Some(src) = loc else {
        return false;
    };
    match src {
        Src::Result => {
            if pressed(button::CROSS) {
                if grid::craft_once() {
                    sfx::confirm();
                } else {
                    sfx::blip();
                }
            }
            if pressed(button::TRIANGLE) {
                let n = grid::craft_all();
                if n > 0 {
                    sfx::confirm();
                } else {
                    sfx::blip();
                }
            }
            return false;
        }
        Src::Catalogue(item) => {
            if pressed(button::CROSS) {
                if unsafe { CARRY.is_empty() } {
                    let max = inventory::item_max_stack(item);
                    if max > 0 {
                        unsafe {
                            CARRY = ItemStack::new(item, max);
                            CARRY_FROM = Src::Catalogue(item);
                        }
                        sfx::blip();
                    }
                }
            } else if pressed(button::TRIANGLE) {
                let max = inventory::item_max_stack(item);
                if max > 0 {
                    let st = ItemStack::new(item, max);
                    let left = unsafe { STOCK.add_stack(st) };
                    if !left.is_empty() {
                        let seed = left.item as u32
                            ^ ((left.count as u32) << 8)
                            ^ ((left.durability as u32) << 16);
                        crate::spawn_player_drop(player, left, seed);
                    }
                    sfx::blip();
                }
            }
            return false;
        }
        _ => {}
    }
    if pressed(button::CROSS) {
        cross_slot(src);
    }
    if pressed(button::SQUARE) {
        square_slot(src, false);
    }
    if pressed(button::TRIANGLE) {
        match src {
            Src::Stock(i) if unsafe { PAGE } == 0 => triangle_storage(i),
            Src::Stock(i) => {
                // Player page storage isn't focused; kept for completeness.
                triangle_storage(i);
            }
            Src::Armor(i) => {
                let _ = equip::take_off(player, i);
                sfx::blip();
            }
            Src::Offhand => unsafe {
                let st = STOCK.offhand;
                if !st.is_empty() {
                    let left = STOCK.add_stack(st);
                    if left.is_empty() {
                        STOCK.offhand = ItemStack::EMPTY;
                    } else {
                        STOCK.offhand = left;
                    }
                    sfx::blip();
                }
            },
            Src::Grid(i) => {
                grid::clear_cell(i);
                sfx::blip();
            }
            _ => {}
        }
    }
    let _ = previous;
    player.selected = held_item();
    false
}

// -- chest input / draw -----------------------------------------------------------------

#[inline(never)]
#[optimize(size)]
fn triangle_chest_slot(slot_idx: usize) {
    unsafe {
        let st = CHEST_INV[OPEN_IDX][slot_idx];
        if st.is_empty() {
            return;
        }
        CHEST_INV[OPEN_IDX][slot_idx] = ItemStack::EMPTY;
        let left = STOCK.add_stack(st);
        if !left.is_empty() {
            CHEST_INV[OPEN_IDX][slot_idx] = left;
        }
        crate::mark_world_dirty();
        sfx::blip();
    }
}

#[inline(never)]
#[optimize(size)]
fn triangle_stock_to_chest(slot_idx: usize) {
    unsafe {
        let st = STOCK.slots[slot_idx];
        if st.is_empty() {
            return;
        }
        STOCK.slots[slot_idx] = ItemStack::EMPTY;
        let left = inventory::add_stack_to_chest_slots(&mut CHEST_INV[OPEN_IDX], st);
        if !left.is_empty() {
            STOCK.slots[slot_idx] = left;
        }
        crate::mark_world_dirty();
        sfx::blip();
    }
}

#[inline(never)]
#[optimize(size)]
pub fn chest_input(idx: usize, pad: ButtonState, previous: ButtonState) {
    unsafe { OPEN_IDX = idx };
    #[cfg(not(target_arch = "mips"))]
    let (ui_left, ui_right) = {
        let ui = crate::ui_mouse();
        let hover = mouse_chest_hover(ui);
        if let Some((cx, cy)) = hover {
            if ui.moved || ui.left || ui.right {
                unsafe {
                    CUR_X = cx;
                    CUR_Y = cy;
                }
            }
        }
        (ui.left && hover.is_some(), ui.right && hover.is_some())
    };
    #[cfg(target_arch = "mips")]
    let (ui_left, ui_right) = (false, false);
    let pressed = |b: u16| {
        pad.pressed_since(previous, b)
            || (b == button::CROSS && ui_left)
            || (b == button::SQUARE && ui_right)
    };
    let (dx, dy, moved) = nav_dirs(pad);
    if moved {
        move_cursor(chest_loc, dx, dy, 7);
        sfx::blip();
        return;
    }
    let Some(src) = chest_loc(unsafe { CUR_X }, unsafe { CUR_Y }) else {
        return;
    };
    if pressed(button::CROSS) {
        cross_slot(src);
    }
    if pressed(button::SQUARE) {
        square_slot(src, false);
    }
    if pressed(button::TRIANGLE) {
        match src {
            Src::Chest(s) => triangle_chest_slot(s),
            Src::Stock(i) => triangle_stock_to_chest(i),
            _ => {}
        }
    }
    if pressed(button::L3) {
        sort_hotbar();
    }
    let _ = idx;
}

// -- furnace input / draw ---------------------------------------------------------------

/// Quick-move (Triangle) a player stack into the open furnace: smeltable
/// stacks fill the input slot up to 64, otherwise fuel stacks load the fuel
/// slot (matching the hand deposit rules).
#[inline(never)]
#[optimize(size)]
fn furnace_quick_in(slot_idx: usize) {
    unsafe {
        let st = STOCK.slots[slot_idx];
        if st.is_empty() {
            return;
        }
        if crate::smelt_result(st.item) != AIR {
            let same = FURN_IN[OPEN_IDX] == st.item;
            let cur = if same {
                FURN_IN_N[OPEN_IDX]
            } else if FURN_IN[OPEN_IDX] == AIR {
                0
            } else {
                64
            };
            let room = 64u16.saturating_sub(cur);
            if room > 0 {
                let add = (st.count as u16).min(room) as u8;
                FURN_IN[OPEN_IDX] = st.item;
                FURN_IN_N[OPEN_IDX] = cur + add as u16;
                let left = st.count - add;
                if left == 0 {
                    STOCK.slots[slot_idx] = ItemStack::EMPTY;
                } else {
                    STOCK.slots[slot_idx].count = left;
                }
                crate::mark_world_dirty();
                sfx::blip();
                return;
            }
        }
        let f = fuel_smelts(st.item);
        if f > 0 {
            if FURN_FUEL[OPEN_IDX] == 0 || FURN_FUEL_KIND[OPEN_IDX] == st.item {
                if FURN_FUEL[OPEN_IDX] == 0 {
                    FURN_FUEL_KIND[OPEN_IDX] = st.item;
                }
                FURN_FUEL[OPEN_IDX] = FURN_FUEL[OPEN_IDX]
                    .saturating_add(f.saturating_mul(st.count as u16));
                STOCK.slots[slot_idx] = ItemStack::EMPTY;
                crate::mark_world_dirty();
            }
        }
        sfx::blip();
    }
}

/// Quick-move the fuel slot back into the pack, returning whole fuel items
/// (partial fuel rounds up to one, like taking it with Cross).
#[inline(never)]
#[optimize(size)]
fn furnace_quick_fuel() {
    unsafe {
        let fuel = FURN_FUEL[OPEN_IDX];
        if fuel == 0 {
            return;
        }
        let kind = FURN_FUEL_KIND[OPEN_IDX];
        let unit = fuel_smelts(kind).max(1);
        let total = ((fuel as u32 + unit as u32 - 1) / unit as u32).min(64) as u16;
        let left = STOCK.add_stack(ItemStack::new(kind, total as u8));
        let placed = total.saturating_sub(left.count as u16);
        if placed > 0 {
            let used = placed.saturating_mul(unit);
            if used >= fuel {
                FURN_FUEL[OPEN_IDX] = 0;
                FURN_FUEL_KIND[OPEN_IDX] = COAL_ORE;
                FURN_PROG[OPEN_IDX] = 0;
            } else {
                FURN_FUEL[OPEN_IDX] = fuel - used;
            }
            crate::mark_world_dirty();
        }
        sfx::blip();
    }
}

#[inline(never)]
#[optimize(size)]
fn furnace_quick_out() {
    unsafe {
        let item = FURN_OUT[OPEN_IDX];
        let n = FURN_OUT_N[OPEN_IDX];
        if item == AIR || n == 0 {
            return;
        }
        let left = inv_give_drop(item, n, 0);
        if left > 0 {
            crate::drop_overflow_item(item, left, 0);
        }
        crate::furnace_took(OPEN_IDX, item, n.min(64));
        FURN_OUT[OPEN_IDX] = AIR;
        FURN_OUT_N[OPEN_IDX] = 0;
        crate::mark_world_dirty();
        sfx::blip();
    }
}

#[inline(never)]
#[optimize(size)]
pub fn furnace_input(idx: usize, pad: ButtonState, previous: ButtonState) {
    unsafe { OPEN_IDX = idx };
    #[cfg(not(target_arch = "mips"))]
    let (ui_left, ui_right) = {
        let ui = crate::ui_mouse();
        let hover = mouse_furn_hover(ui);
        if let Some((cx, cy)) = hover {
            if ui.moved || ui.left || ui.right {
                unsafe {
                    CUR_X = cx;
                    CUR_Y = cy;
                }
            }
        }
        (ui.left && hover.is_some(), ui.right && hover.is_some())
    };
    #[cfg(target_arch = "mips")]
    let (ui_left, ui_right) = (false, false);
    let pressed = |b: u16| {
        pad.pressed_since(previous, b)
            || (b == button::CROSS && ui_left)
            || (b == button::SQUARE && ui_right)
    };
    let (dx, dy, moved) = nav_dirs(pad);
    if moved {
        move_cursor(furn_loc, dx, dy, 5);
        sfx::blip();
        return;
    }
    let Some(src) = furn_loc(unsafe { CUR_X }, unsafe { CUR_Y }) else {
        return;
    };
    match src {
        Src::FurnFuel => {
            if pressed(button::CROSS) {
                if unsafe { CARRY.is_empty() } {
                    withdraw_fuel(false);
                } else {
                    deposit_fuel(false);
                }
            } else if pressed(button::SQUARE) {
                if unsafe { CARRY.is_empty() } {
                    withdraw_fuel(true);
                } else {
                    deposit_fuel(true);
                }
            } else if pressed(button::TRIANGLE) {
                furnace_quick_fuel();
            }
        }
        Src::FurnOut => {
            if pressed(button::CROSS) {
                if unsafe { CARRY.is_empty() } {
                    let st = get_src(Src::FurnOut);
                    if !st.is_empty() {
                        set_src(Src::FurnOut, ItemStack::EMPTY);
                        unsafe {
                            CARRY = st;
                            CARRY_FROM = Src::FurnOut;
                        }
                        sfx::blip();
                    }
                } else {
                    // Put hand into output is refused.
                    sfx::blip();
                }
            } else if pressed(button::TRIANGLE) {
                furnace_quick_out();
            }
        }
        _ => {
            if pressed(button::CROSS) {
                cross_slot(src);
            }
            if pressed(button::SQUARE) {
                square_slot(src, false);
            }
            if pressed(button::TRIANGLE) {
                match src {
                    Src::Stock(i) => furnace_quick_in(i),
                    Src::FurnIn => {
                        let st = get_src(Src::FurnIn);
                        if !st.is_empty() {
                            let left = unsafe { STOCK.add_stack(st) };
                            if left.is_empty() {
                                set_src(Src::FurnIn, ItemStack::EMPTY);
                            } else {
                                set_src(Src::FurnIn, left);
                            }
                            sfx::blip();
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

// -- drawing screens --------------------------------------------------------------------

#[inline(never)]
#[optimize(size)]
fn draw_slot_at(font: &FontAtlas, x: i16, y: i16, src: Option<Src>, creative: bool) {
    slot(x, y);
    let Some(s) = src else { return };
    match s {
        Src::Result => {
            if let Some((out, qty)) = grid::output() {
                draw_icon(x + 1, y + 1, out, 128);
                if qty > 1 {
                    draw_count(x, y, qty);
                }
            }
        }
        Src::Catalogue(item) => {
            draw_icon(x + 1, y + 1, item, 128);
        }
        Src::FurnFuel => {
            // Fuel is stored as half-smelt burn units, not a stack. Draw its
            // item and the number of whole smelts still left on it (8 on one
            // coal; 7 after one item).
            let fuel = unsafe { FURN_FUEL[OPEN_IDX] };
            if fuel > 0 {
                let kind = unsafe { FURN_FUEL_KIND[OPEN_IDX] };
                draw_icon(x + 1, y + 1, kind, 128);
                let smelts = fuel / FUEL_PER_SMELT;
                if smelts > 0 {
                    draw_count(x, y, smelts);
                }
            }
        }
        _ => {
            let st = get_src(s);
            draw_stack(x, y, st, creative);
        }
    }
    let _ = font;
}

#[inline(never)]
#[optimize(size)]
fn draw_cursor_at(x: i16, y: i16) {
    frame(x, y, CURSOR);
    draw_hand_at(x, y);
}

/// Name of the item currently under the slot cursor (or carried on it).
#[inline(never)]
#[optimize(size)]
fn cursor_item_name(page: u8) -> &'static str {
    unsafe {
        if !CARRY.is_empty() {
            return block_name(CARRY.item);
        }
        let src = match page {
            0 => storage_loc(CUR_X, CUR_Y),
            1 => player_loc(CUR_X, CUR_Y),
            _ => catalogue_loc(CUR_X, CUR_Y),
        };
        match src {
            Some(Src::Catalogue(item)) => block_name(item),
            Some(Src::Result) => match grid::output() {
                Some((out, _)) => block_name(out),
                None => "",
            },
            Some(Src::Grid(i)) => {
                let k = grid::kind(i);
                if k == AIR { "" } else { block_name(k) }
            }
            Some(Src::FurnFuel) => {
                if FURN_FUEL[OPEN_IDX] > 0 {
                    block_name(FURN_FUEL_KIND[OPEN_IDX])
                } else {
                    ""
                }
            }
            Some(s) => {
                let st = get_src(s);
                if st.is_empty() { "" } else { block_name(st.item) }
            }
            None => "",
        }
    }
}

#[inline(never)]
#[optimize(size)]
pub fn draw_inventory(font: &FontAtlas, _player: &Player) {
    if crate::legacy::active() {
        crate::legacy::draw_inventory(font, _player);
        return;
    }
    let creative = crate::mode::creative();
    let page = unsafe { PAGE };
    dim_screen();
    panel(8, 3, 304, 207);
    draw_centered(font, 8, "INVENTORY", MC_INK);
    // page tabs hint
    let mut pb = [0u8; 5];
    let mut pc = [0u8; 5];
    let p1 = number(page as u16 + 1, &mut pb);
    let p2 = number(page_count() as u16, &mut pc);
    let px = 262;
    ui_text(font, px, 8, p1, MC_INK);
    ui_text(font, px + p1.len() as i16 * 8, 8, "/", MC_INK);
    ui_text(font, px + p1.len() as i16 * 8 + 8, 8, p2, MC_INK);
    if page == 0 {
        ui_text(font, GRID_X, 40, "STORAGE", MC_INK);
        let mut cy = 0;
        while cy < 4 {
            let mut cx = 0;
            while cx < COLS {
                let src = storage_loc(cx, cy);
                let x = GRID_X + cx as i16 * SLOT;
                let y = GRID_Y + cy as i16 * SLOT;
                draw_slot_at(font, x, y, src, creative);
                if cy == HOT_ROW && cx == unsafe { STOCK.selected } as usize {
                    frame(x, y, (0xB0, 0xB0, 0xB8));
                }
                if cx == unsafe { CUR_X } && cy == unsafe { CUR_Y } {
                    draw_cursor_at(x, y);
                }
                cx += 1;
            }
            cy += 1;
        }
        slot_prompt(font);
    } else if page == 1 {
        ui_text(font, GRID_X, 40, "PLAYER", MC_INK);
        // armor + offhand + grid + output
        let mut cy = 0;
        while cy < 2 {
            let mut cx = 0;
            while cx < COLS {
                let src = player_loc(cx, cy);
                let x = GRID_X + cx as i16 * SLOT;
                let y = GRID_Y + cy as i16 * SLOT;
                if let Some(Src::Armor(i)) = src {
                    slot(x, y);
                    let st = unsafe { STOCK.armor[i] };
                    if st.is_empty() {
                        draw_tile(x + 1, y + 1, armor_tile(i), (30, 30, 36));
                    } else {
                        draw_stack(x, y, st, creative);
                    }
                } else if let Some(Src::Offhand) = src {
                    slot(x, y);
                    let st = unsafe { STOCK.offhand };
                    if st.is_empty() {
                        draw_tile(x + 1, y + 1, tex::T_I_BOW, (30, 30, 36));
                    } else {
                        draw_stack(x, y, st, creative);
                    }
                } else if let Some(Src::Grid(i)) = src {
                    slot(x, y);
                    let k = grid::kind(i);
                    let n = grid::count(i);
                    if k != AIR && n > 0 {
                        draw_icon(x + 1, y + 1, k, 128);
                        if n > 1 {
                            draw_count(x, y, n);
                        }
                    }
                } else if let Some(Src::Result) = src {
                    draw_slot_at(font, x, y, src, creative);
                } else if src.is_none() {
                    // decorative empty
                }
                if src.is_some() {
                    if cx == unsafe { CUR_X } && cy == unsafe { CUR_Y } {
                        draw_cursor_at(x, y);
                    }
                }
                cx += 1;
            }
            cy += 1;
        }
        // figure below the armor row
        mc_slot(GRID_X, 94, 54, 68);
        equip::draw_figure(GRID_X + 11, 98, _player);
        ui_text(font, GRID_X + 65, 104, "ARMOR", MC_INK);
        let mut nb = [0u8; 5];
        let (pts, _) = armor_points(_player);
        ui_text(font, GRID_X + 65, 116, "DEF", LABEL);
        ui_text(font, GRID_X + 65 + 28, 116, number(pts as u16, &mut nb), LABEL);
        ui_text(font, GRID_X + 65, 128, "2X2 CRAFT", LABEL);
        slot_prompt(font);
    } else {
        let tab = page as usize - 2;
        ui_text(font, GRID_X, 40, crate::layout::tab_name(tab), MC_INK);
        let table = crate::layout::tab_table(tab);
        let np = if table.is_empty() { 1 } else { (table.len() + 35) / 36 };
        let mut pb2 = [0u8; 5];
        let mut pc2 = [0u8; 5];
        let p1 = number(unsafe { CAT_PAGE as u16 + 1 }, &mut pb2);
        let p2 = number(np as u16, &mut pc2);
        let px = 220;
        ui_text(font, px, 40, "PAGE", MC_INK);
        ui_text(font, px + 40, 40, p1, MC_INK);
        ui_text(font, px + 40 + p1.len() as i16 * 8, 40, "/", MC_INK);
        ui_text(font, px + 48 + p1.len() as i16 * 8, 40, p2, MC_INK);
        let mut cy = 0;
        while cy < 4 {
            let mut cx = 0;
            while cx < COLS {
                let src = catalogue_loc(cx, cy);
                let x = GRID_X + cx as i16 * SLOT;
                let y = GRID_Y + cy as i16 * SLOT;
                draw_slot_at(font, x, y, src, creative);
                if src.is_some() && cx == unsafe { CUR_X } && cy == unsafe { CUR_Y } {
                    draw_cursor_at(x, y);
                }
                cx += 1;
            }
            cy += 1;
        }
        catalogue_prompt(font);
    }
    // Name of the highlighted/carried item in the open space under the grid.
    let name = cursor_item_name(page);
    if !name.is_empty() {
        let x = (SCREEN_W as i16 - name.len() as i16 * 8) / 2;
        ui_text(font, x, 156, name, MC_INK);
    }
}

#[inline(never)]
#[optimize(size)]
pub fn draw_chest(font: &FontAtlas, idx: usize, _player: &Player) {
    unsafe { OPEN_IDX = idx };
    let creative = crate::mode::creative();
    dim_screen();
    panel(8, 3, 304, 207);
    draw_centered(font, 8, "CHEST", MC_INK);
    const CHEST_Y: i16 = 40;
    const MAIN_Y: i16 = 110;
    const HOT_Y: i16 = 174;
    let mut cy = 0;
    while cy < 7 {
        let y = if cy < 3 {
            CHEST_Y + cy as i16 * SLOT
        } else if cy < 6 {
            MAIN_Y + (cy as i16 - 3) * SLOT
        } else {
            HOT_Y
        };
        let mut cx = 0;
        while cx < COLS {
            let src = chest_loc(cx, cy);
            let x = GRID_X + cx as i16 * SLOT;
            draw_slot_at(font, x, y, src, creative);
            if cx == unsafe { CUR_X } && cy == unsafe { CUR_Y } {
                draw_cursor_at(x, y);
            }
            cx += 1;
        }
        cy += 1;
    }
    slot_prompt(font);
}

#[inline(never)]
#[optimize(size)]
pub fn draw_furnace(font: &FontAtlas, idx: usize, _player: &Player) {
    unsafe { OPEN_IDX = idx };
    let creative = crate::mode::creative();
    dim_screen();
    panel(8, 3, 304, 207);
    draw_centered(font, 8, "FURNACE", MC_INK);
    const TOP_Y: i16 = 48;
    const MAIN_Y: i16 = 94;
    const HOT_Y: i16 = 154;
    let mut cy = 0;
    while cy < 5 {
        let y = if cy == 0 {
            TOP_Y
        } else if cy <= 3 {
            MAIN_Y + (cy as i16 - 1) * SLOT
        } else {
            HOT_Y
        };
        let mut cx = 0;
        while cx < COLS {
            // The top row only has the three furnace slots (input, fuel,
            // output); the other columns are dead navigation cells, not slots.
            if cy != 0 || cx == 2 || cx == 4 || cx == 6 {
                let src = furn_loc(cx, cy);
                let x = GRID_X + cx as i16 * SLOT;
                draw_slot_at(font, x, y, src, creative);
                if cx == unsafe { CUR_X } && cy == unsafe { CUR_Y } && src.is_some() {
                    draw_cursor_at(x, y);
                }
            }
            cx += 1;
        }
        cy += 1;
    }
    ui_text(font, GRID_X + 2 * SLOT, TOP_Y - 10, "IN", MC_INK);
    ui_text(font, GRID_X + 4 * SLOT, TOP_Y - 10, "FUEL", MC_INK);
    ui_text(font, GRID_X + 6 * SLOT, TOP_Y - 10, "OUT", MC_INK);
    // progress bar between input and output
    let pg = unsafe { FURN_PROG[idx] } as i32;
    let w = (pg * 36 / 200).clamp(0, 36) as i16;
    if w > 0 {
        rect(GRID_X + 3 * SLOT + 2, TOP_Y + 6, w, 3, 240, 160, 50);
    }
    slot_prompt(font);
}
