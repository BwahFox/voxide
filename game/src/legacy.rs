//! Compatibility playback for pre-v25 (0.9.x) demo snapshots.
//!
//! Old demos were recorded against the count-per-kind inventory, global tool
//! tiers and the old tabbed inventory screen. Normal play and new recordings
//! use the real slot inventory in `inventory.rs`/`inv.rs`; only when a pre-v25
//! demo snapshot is loaded does this small legacy state drive those rules so
//! the recorded input stream stays deterministic. It adds no save format and
//! never runs for card worlds or new recordings.

use crate::hand::{self, Btn, Spot, Zone};
use crate::inventory;
use crate::*;

const OFF_HOTBAR_SEL: usize = 41;
const OFF_HOTBAR: usize = 42;
const OFF_INV: usize = 52;
const OFF_EXTRA: usize = 308;
const OFF_EQUIP: usize = 452;

const TABS: usize = 4;
const ROWS: usize = 4;
const PER_PAGE: usize = COLS * ROWS;
const HOT_ROW: usize = ROWS;
const COLS: usize = 9;
const SLOT: i16 = 18;
const GRID_X: i16 = HOTBAR_X0;
const GRID_Y: i16 = 53;
const FROM_GRID: i8 = -1;

#[derive(Copy, Clone)]
struct State {
    inv: [u16; BLOCK_KINDS],
    hotbar: [u8; HOTBAR_VIS],
    hotbar_sel: u8,
    tier: [u8; 4], // pick, axe, shovel, sword
    tool_dur: [u16; 4],
    worn: [u8; 4],
    armor_dur: [u16; 4],
    item_dur: [u16; 3],
    offhand: u8,
    weapon: u8,
    spare: [u16; ARMOR_KINDS as usize],
}

const EMPTY: State = State {
    inv: [0; BLOCK_KINDS],
    hotbar: [AIR; HOTBAR_VIS],
    hotbar_sel: 0,
    tier: [0; 4],
    tool_dur: [0; 4],
    worn: [AIR; 4],
    armor_dur: [0; 4],
    item_dur: [0; 3],
    offhand: AIR,
    weapon: 0,
    spare: [0; ARMOR_KINDS as usize],
};

static mut S: State = EMPTY;
static mut ACTIVE: bool = false;
static mut LOADING: bool = false;

// Old inventory-screen state.
static mut TAB: usize = 0;
static mut PAGE: usize = 0;
static mut CUR_X: usize = 0;
static mut CUR_Y: usize = 0;
static mut SHOW_ALL: bool = false;
static mut ON_PLAYER: bool = false;
static mut CARRY: u8 = AIR;
static mut CARRY_N: u16 = 0;
static mut CARRY_FROM: i8 = FROM_GRID;
static mut NAV_T: [u16; 4] = [0; 4];
static mut FRESH: bool = false;

pub(crate) fn loading() -> bool {
    unsafe { LOADING }
}

#[inline]
pub(crate) fn begin_load() {
    unsafe { LOADING = true };
}

#[inline]
pub(crate) fn end_load() {
    unsafe { LOADING = false };
}

#[inline]
pub(crate) fn active() -> bool {
    unsafe { ACTIVE }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn reset() {
    unsafe {
        S = EMPTY;
        ACTIVE = false;
        TAB = 0;
        PAGE = 0;
        CUR_X = 0;
        CUR_Y = 0;
        SHOW_ALL = false;
        ON_PLAYER = false;
        CARRY = AIR;
        CARRY_N = 0;
        CARRY_FROM = FROM_GRID;
        NAV_T = [0; 4];
        FRESH = false;
    }
}

/// Read the old count/hotbar/tool/armor fields from a v23/v24 demo snapshot.
#[inline(never)]
#[optimize(size)]
pub(crate) fn load_v24(buf: &[u8]) {
    if buf.len() < OFF_EQUIP + 24 {
        return;
    }
    let mut st = State {
        inv: [0; BLOCK_KINDS],
        hotbar: [AIR; HOTBAR_VIS],
        hotbar_sel: (buf[OFF_HOTBAR_SEL] as usize % HOTBAR_VIS) as u8,
        tier: [buf[22], buf[38], buf[39], buf[40]],
        tool_dur: [0; 4],
        worn: [AIR; 4],
        armor_dur: [0; 4],
        item_dur: [0; 3],
        offhand: AIR,
        weapon: 0,
        spare: [0; ARMOR_KINDS as usize],
    };
    let mut i = 0usize;
    while i < HOTBAR_VIS {
        st.hotbar[i] = kind_of(buf[OFF_HOTBAR + i]);
        i += 1;
    }
    i = 0;
    while i < BLOCK_KINDS {
        st.inv[i] = u16::from_le_bytes([buf[OFF_INV + i * 2], buf[OFF_INV + i * 2 + 1]]);
        i += 1;
    }
    i = 0;
    while i < 4 {
        st.tool_dur[i] = u16::from_le_bytes([
            buf[OFF_EXTRA + 16 + i * 2],
            buf[OFF_EXTRA + 16 + i * 2 + 1],
        ]);
        st.armor_dur[i] = u16::from_le_bytes([
            buf[OFF_EXTRA + 24 + i * 2],
            buf[OFF_EXTRA + 24 + i * 2 + 1],
        ]);
        let w = kind_of(buf[OFF_EQUIP + i]);
        if let Some((_, slot)) = armor_piece(w) {
            if slot == i && st.armor_dur[i] > 0 {
                st.worn[i] = w;
            } else {
                st.armor_dur[i] = 0;
            }
        } else {
            st.armor_dur[i] = 0;
        }
        i += 1;
    }
    i = 0;
    while i < 3 {
        st.item_dur[i] = u16::from_le_bytes([
            buf[OFF_EXTRA + 32 + i * 2],
            buf[OFF_EXTRA + 32 + i * 2 + 1],
        ]);
        i += 1;
    }
    st.offhand = kind_of(buf[OFF_EQUIP + 4]);
    let w = buf[OFF_EQUIP + 5];
    st.weapon = if matches!(w, TOOL_NONE | TOOL_PICK | TOOL_AXE | TOOL_SHOVEL | TOOL_SWORD) {
        w
    } else {
        TOOL_NONE
    };
    i = 0;
    while i < st.spare.len() {
        st.spare[i] = u16::from_le_bytes([
            buf[OFF_EQUIP + 8 + i * 2],
            buf[OFF_EQUIP + 8 + i * 2 + 1],
        ]);
        i += 1;
    }
    unsafe {
        S = st;
        ACTIVE = true;
        TAB = 0;
        PAGE = 0;
        CUR_X = 0;
        CUR_Y = 0;
        SHOW_ALL = false;
        CARRY = AIR;
        CARRY_N = 0;
        CARRY_FROM = FROM_GRID;
        NAV_T = [0; 4];
        FRESH = false;
    }
}

// -- gameplay hooks ---------------------------------------------------------

#[inline]
pub(crate) fn held_item() -> u8 {
    unsafe { S.hotbar[S.hotbar_sel as usize % HOTBAR_VIS] }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn sync_player(p: &mut Player) {
    unsafe {
        if !mode::creative() {
            let mut i = 0usize;
            while i < HOTBAR_VIS {
                let k = S.hotbar[i];
                if k != AIR && S.inv[k as usize] == 0 {
                    S.hotbar[i] = AIR;
                }
                i += 1;
            }
        }
        p.selected = S.hotbar[S.hotbar_sel as usize % HOTBAR_VIS];
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn sync_stock() {
    let st = unsafe { S };
    unsafe {
        STOCK.clear();
        STOCK.set_selected(st.hotbar_sel as usize);
        let mut i = 0usize;
        while i < HOTBAR_VIS {
            let k = st.hotbar[i];
            if k != AIR {
                let n = st.inv[k as usize].min(64) as u8;
                STOCK.slots[i] = if n > 0 {
                    inventory::ItemStack::new(k, n)
                } else if mode::creative() {
                    inventory::ItemStack::new(k, 1)
                } else {
                    inventory::ItemStack::EMPTY
                };
            }
            i += 1;
        }
        i = 0;
        while i < 4 {
            if st.worn[i] != AIR && st.armor_dur[i] > 0 {
                STOCK.armor[i] = inventory::ItemStack::with_durability(st.worn[i], 1, st.armor_dur[i]);
            }
            i += 1;
        }
        if st.offhand != AIR {
            let n = st.inv[st.offhand as usize].min(64) as u8;
            STOCK.offhand = inventory::ItemStack::new(st.offhand, if n > 0 { n } else { 1 });
        }
    }
}

#[inline]
pub(crate) fn inv_count(item: u8) -> u16 {
    unsafe { S.inv[item as usize] }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn inv_take(block: u8) -> bool {
    if mode::creative() {
        return true;
    }
    unsafe {
        let k = kind_of(block);
        if k != AIR && S.inv[k as usize] > 0 {
            S.inv[k as usize] -= 1;
            mark_world_dirty();
            true
        } else {
            false
        }
    }
}

fn holdable_old(item: u8) -> bool {
    in_placeable(item) || inv::is_material(item) || armor_piece(item).is_some()
}

fn hotbar_add_old(item: u8) {
    if !holdable_old(item) {
        return;
    }
    unsafe {
        let mut i = 0usize;
        while i < HOTBAR_VIS {
            if S.hotbar[i] == item {
                return;
            }
            i += 1;
        }
        i = 0;
        while i < HOTBAR_VIS {
            if S.hotbar[i] == AIR {
                S.hotbar[i] = item;
                return;
            }
            i += 1;
        }
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn inv_give(item: u8, n: u16) {
    if n == 0 {
        return;
    }
    let item = kind_of(item);
    if item == AIR || item as usize >= BLOCK_KINDS {
        return;
    }
    unsafe {
        if S.inv[item as usize] == 0 {
            hotbar_add_old(item);
        }
        S.inv[item as usize] = S.inv[item as usize].saturating_add(n);
    }
    mark_world_dirty();
}

#[inline]
pub(crate) fn tool_tier(class: u8) -> u8 {
    unsafe {
        match class {
            TOOL_PICK => S.tier[0],
            TOOL_AXE => S.tier[1],
            TOOL_SHOVEL => S.tier[2],
            TOOL_SWORD => S.tier[3],
            _ => 0,
        }
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn can_harvest(block: u8) -> bool {
    let (pick, shovel) = unsafe { (S.tier[0], S.tier[2]) };
    match kind_of(block) {
        STONE | COBBLE | BRICK | SLAB | STAIRS_N | STAIRS_E | STAIRS_S | STAIRS_W | FURNACE
        | ENCHANT | CINDERSTONE | VOID_STONE | COAL_ORE | IRON_ORE | GOLD_ORE | DIAMOND_ORE
        | OBSIDIAN => pick >= mine_min_tier(block).max(1),
        SNOW => shovel >= 1,
        _ => true,
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn weapon_of() -> (u8, u8) {
    let (class, tier) = unsafe { (S.weapon, S.tier) };
    let t = match class {
        TOOL_PICK => tier[0],
        TOOL_AXE => tier[1],
        TOOL_SHOVEL => tier[2],
        TOOL_SWORD => tier[3],
        _ => 0,
    };
    if class != TOOL_NONE && t > 0 {
        (class, t)
    } else {
        (TOOL_NONE, 0)
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn wear_tool(class: u8, uses: u16) {
    if mode::creative() || class == TOOL_NONE {
        return;
    }
    unsafe {
        if S.tier[class as usize - 1] == 0 {
            return;
        }
        S.tool_dur[class as usize - 1] = S.tool_dur[class as usize - 1].saturating_sub(uses);
        if S.tool_dur[class as usize - 1] == 0 {
            S.tier[class as usize - 1] = 0;
            sfx::break_block();
            EQUIP_MSG = "TOOL BROKE";
            EQUIP_T = 100;
        }
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn step_hotbar(dir: i32) {
    unsafe {
        let n = HOTBAR_VIS as i32;
        S.hotbar_sel = ((S.hotbar_sel as i32 + dir + n) % n) as u8;
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn swap_hands(p: &mut Player) {
    unsafe {
        let sel = S.hotbar_sel as usize % HOTBAR_VIS;
        let held = S.hotbar[sel];
        if held == AIR && S.offhand == AIR {
            return;
        }
        S.hotbar[sel] = S.offhand;
        S.offhand = held;
        p.selected = S.hotbar[sel];
    }
    p.attack_t = 0;
    sfx::blip();
}

// -- old inventory screen ---------------------------------------------------

fn nav_repeat(held: bool, t: &mut u16) -> bool {
    if !held {
        *t = 0;
        return false;
    }
    *t = t.saturating_add(1);
    *t == 1 || (*t > 18 && (*t - 18) % 4 == 0)
}

fn pages(n: usize) -> usize {
    if n == 0 {
        1
    } else {
        (n + PER_PAGE - 1) / PER_PAGE
    }
}

fn listed(item: u8) -> bool {
    let mut t = 0;
    while t < TABS {
        if crate::layout::tab_table(t).contains(&item) {
            return true;
        }
        t += 1;
    }
    false
}

#[optimize(size)]
fn tab_list(tab: usize, all: bool, out: &mut [u8; BLOCK_KINDS]) -> usize {
    let table = crate::layout::tab_table(tab);
    let mut n = 0;
    let mut i = 0;
    while i < table.len() {
        let k = table[i];
        if all || unsafe { S.inv[k as usize] } > 0 {
            out[n] = k;
            n += 1;
        }
        i += 1;
    }
    if tab == TABS - 1 {
        let mut k = 1;
        while k < BLOCK_KINDS {
            if unsafe { S.inv[k] } > 0 && !listed(k as u8) {
                out[n] = k as u8;
                n += 1;
            }
            k += 1;
        }
    }
    n
}

fn cursor_item(list: &[u8; BLOCK_KINDS], n: usize) -> u8 {
    unsafe {
        if CUR_Y >= ROWS {
            return AIR;
        }
        let i = PAGE * PER_PAGE + CUR_Y * COLS + CUR_X;
        if i < n {
            list[i]
        } else {
            AIR
        }
    }
}

fn creative_stack(item: u8) {
    if mode::creative() && unsafe { S.inv[item as usize] } == 0 {
        unsafe { S.inv[item as usize] = 64 };
    }
}

fn hotbar_slot_of(item: u8) -> Option<usize> {
    let mut i = 0usize;
    while i < HOTBAR_VIS {
        if unsafe { S.hotbar[i] } == item {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn inventory_open(selected: u8) {
    unsafe {
        SHOW_ALL = false;
        CARRY = AIR;
        CARRY_N = 0;
        CARRY_FROM = FROM_GRID;
        ON_PLAYER = !mode::creative();
        TAB = 0;
        PAGE = 0;
        CUR_X = 0;
        CUR_Y = 0;
        NAV_T = [0; 4];
        FRESH = true;
    }
    if selected == AIR {
        return;
    }
    let mut list = [0u8; BLOCK_KINDS];
    let mut t = 0;
    while t < TABS {
        let n = tab_list(t, false, &mut list);
        let mut i = 0;
        while i < n {
            if list[i] == selected {
                unsafe {
                    TAB = t;
                    PAGE = i / PER_PAGE;
                    CUR_X = i % COLS;
                    CUR_Y = (i % PER_PAGE) / COLS;
                }
                return;
            }
            i += 1;
        }
        t += 1;
    }
}

fn sort_hotbar() {
    unsafe {
        let sel_item = S.hotbar[S.hotbar_sel as usize % HOTBAR_VIS];
        let mut a = 0usize;
        while a < HOTBAR_VIS {
            let mut b = a + 1;
            while b < HOTBAR_VIS {
                let ka = S.hotbar[a];
                let kb = S.hotbar[b];
                let swap = if ka == AIR {
                    kb != AIR
                } else if kb == AIR {
                    false
                } else {
                    block_name(kb).as_bytes() < block_name(ka).as_bytes()
                };
                if swap {
                    S.hotbar[a] = kb;
                    S.hotbar[b] = ka;
                }
                b += 1;
            }
            a += 1;
        }
        if sel_item != AIR {
            let mut i = 0;
            while i < HOTBAR_VIS {
                if S.hotbar[i] == sel_item {
                    S.hotbar_sel = i as u8;
                    break;
                }
                i += 1;
            }
        }
    }
    mark_world_dirty();
    sfx::blip();
}

fn drop_on_hotbar(j: usize, _p: &mut Player) {
    unsafe {
        let item = CARRY;
        let occupant = S.hotbar[j];
        let from_off = S.offhand == item;
        if let Some(k) = hotbar_slot_of(item) {
            S.hotbar[k] = AIR;
        }
        if from_off {
            S.offhand = AIR;
        }
        S.hotbar[j] = item;
        creative_stack(item);
        CARRY = AIR;
        mark_world_dirty();
        if occupant != AIR && occupant != item {
            if from_off {
                S.offhand = occupant;
            } else if CARRY_FROM >= 0 {
                S.hotbar[CARRY_FROM as usize] = occupant;
            } else {
                CARRY = occupant;
                CARRY_FROM = FROM_GRID;
            }
        }
    }
}

fn item_spot(hot: bool, kind: u8, holding: bool) -> Spot {
    let count = if kind == AIR {
        0
    } else {
        unsafe { S.inv[kind as usize] }
    };
    let full = kind != AIR
        && (hot
            || ((count > 0 || mode::virtual_creative()) && holdable_old(kind)));
    Spot {
        zone: if hot { Zone::Hotbar } else { Zone::Grid },
        full,
        count,
        holding,
        same: holding && unsafe { CARRY } == kind,
        from_other: false,
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn inventory_input(pad: ButtonState, previous: ButtonState, player: &mut Player) -> bool {
    let pressed = |b: u16| pad.pressed_since(previous, b);
    unsafe {
        if FRESH {
            FRESH = false;
            return false;
        }
    }
    if pressed(button::CIRCLE) {
        if unsafe { CARRY } != AIR {
            unsafe { CARRY = AIR };
            sfx::blip();
            return false;
        }
        return true;
    }
    let mut list = [0u8; BLOCK_KINDS];
    let all = unsafe { SHOW_ALL };
    let mut n = tab_list(unsafe { TAB }, all, &mut list);
    if pressed(button::L1) || pressed(button::R1) {
        unsafe {
            let d = if ON_PLAYER { 0 } else { TAB + 1 };
            let nd = if pressed(button::R1) {
                (d + 1) % (TABS + 1)
            } else {
                (d + TABS) % (TABS + 1)
            };
            ON_PLAYER = nd == 0;
            if nd > 0 {
                TAB = nd - 1;
            }
            PAGE = 0;
            CUR_X = 0;
            CUR_Y = if CUR_Y == HOT_ROW { HOT_ROW } else { 0 };
        }
        n = tab_list(unsafe { TAB }, all, &mut list);
        sfx::blip();
    }
    if pressed(button::L3) {
        sort_hotbar();
        return false;
    }
    if unsafe { ON_PLAYER } {
        // The old demos only pass through the player page; the item tab
        // actions are what they use.
        sync_player(player);
        return false;
    }
    if pressed(button::SELECT) && !mode::creative() {
        unsafe {
            SHOW_ALL = !SHOW_ALL;
            PAGE = 0;
        }
        n = tab_list(unsafe { TAB }, !all, &mut list);
        sfx::blip();
    }
    let np = pages(n);
    if np > 1 && (pressed(button::L2) || pressed(button::R2)) {
        unsafe {
            PAGE = if pressed(button::R2) {
                (PAGE + 1) % np
            } else {
                (PAGE + np - 1) % np
            };
        }
        sfx::blip();
    }
    unsafe {
        if PAGE >= np {
            PAGE = np - 1;
        }
    }
    let dirs = [button::UP, button::DOWN, button::LEFT, button::RIGHT];
    let mut d = 0;
    while d < 4 {
        let rep = {
            let t = unsafe { &mut NAV_T[d] };
            nav_repeat(pad.is_held(dirs[d]), t)
        };
        if rep {
            unsafe {
                match d {
                    0 => CUR_Y = (CUR_Y + HOT_ROW) % (HOT_ROW + 1),
                    1 => CUR_Y = (CUR_Y + 1) % (HOT_ROW + 1),
                    2 => CUR_X = (CUR_X + COLS - 1) % COLS,
                    _ => CUR_X = (CUR_X + 1) % COLS,
                }
            }
            sfx::blip();
        }
        d += 1;
    }
    let (cx, cy) = unsafe { (CUR_X, CUR_Y) };
    let item = cursor_item(&list, n);
    let hot = cy == HOT_ROW;
    let kind = if hot { unsafe { S.hotbar[cx] } } else { item };
    let holding = unsafe { CARRY != AIR };
    let s = item_spot(hot, kind, holding);
    if pressed(button::CROSS) {
        match hand::decide(s, Btn::Cross) {
            hand::Act::Take => {
                creative_stack(kind);
                unsafe {
                    CARRY = kind;
                    CARRY_N = S.inv[kind as usize];
                    CARRY_FROM = if hot { cx as i8 } else { FROM_GRID };
                }
            }
            hand::Act::Place | hand::Act::Swap => drop_on_hotbar(cx, player),
            _ => {}
        }
        sfx::blip();
    }
    if pressed(button::SQUARE) && hand::decide(s, Btn::Square) == hand::Act::Half {
        if kind != AIR {
            unsafe {
                CARRY = kind;
                CARRY_N = hand::half(s.count);
                CARRY_FROM = FROM_GRID;
            }
        }
        sfx::blip();
    }
    if pressed(button::TRIANGLE) {
        match hand::decide(s, Btn::Triangle) {
            hand::Act::ToHotbar => {
                if hotbar_slot_of(item).is_some() {
                    // already on the hotbar
                } else if let Some(j) = hotbar_slot_of(AIR) {
                    creative_stack(item);
                    unsafe { S.hotbar[j] = item };
                }
            }
            hand::Act::ToPack => unsafe {
                if CARRY == S.hotbar[cx] {
                    CARRY = AIR;
                }
                S.hotbar[cx] = AIR;
                mark_world_dirty();
            },
            _ => {}
        }
        sfx::blip();
    }
    unsafe {
        // Keep the cached selected kind and HUD stacks in step while the old
        // screen is open (old demos expect the same values as gameplay).
        if !ON_PLAYER {
            sync_stock();
        }
    }
    sync_player(player);
    false
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn draw_inventory(font: &FontAtlas, _player: &Player) {
    let (tab, page, all, cx, cy, carry) = unsafe { (TAB, PAGE, SHOW_ALL, CUR_X, CUR_Y, CARRY) };
    let mut list = [0u8; BLOCK_KINDS];
    let n = tab_list(tab, all, &mut list);
    inv::panel(8, 3, 304, 207);
    draw_centered(font, 8, "INVENTORY", MC_INK);
    let page_tiles = [
        tex::T_I_ARMOR,
        tex::T_GRASS_SIDE,
        tex::T_I_BOW,
        tex::T_I_BREAD,
        tex::T_I_COAL,
    ];
    if unsafe { ON_PLAYER } {
        inv::tabs(font, 20, &page_tiles, 0);
        ui_text(font, GRID_X, 60, "PLAYER", MC_INK);
        return;
    }
    inv::tabs(font, 20, &page_tiles, tab + 1);
    ui_text(font, GRID_X, 43, crate::layout::tab_name(tab), MC_INK);
    let mut k = 0usize;
    while k < PER_PAGE {
        let x = GRID_X + (k % COLS) as i16 * SLOT;
        let y = GRID_Y + (k / COLS) as i16 * SLOT;
        inv::slot(x, y);
        let i = page * PER_PAGE + k;
        if i < n {
            let b = list[i];
            let c = unsafe { S.inv[b as usize] };
            draw_icon(x + 1, y + 1, b, if c == 0 && !mode::creative() { 48 } else { 128 });
            if c > 1 && !mode::creative() {
                draw_count(x, y, c);
            }
        }
        k += 1;
    }
    let hot = cy == HOT_ROW;
    let shown_kind = if hot {
        unsafe { S.hotbar[cx] }
    } else {
        cursor_item(&list, n)
    };
    let shown = if carry != AIR { carry } else { shown_kind };
    if shown != AIR {
        draw_icon(22, 135, shown, 128);
        if carry == AIR {
            ui_text(font, 42, 134, block_name(shown), (0xE0, 0xE0, 0xE0));
        }
    }
    ui_text(font, 16, 194, "X TAKE  [] HALF  /\\ QUICK  O BACK", (0xA8, 0xA8, 0xA8));
    let (sx, sy) = if hot {
        (HOTBAR_X0 + cx as i16 * SLOT, HUD_HOTBAR_Y)
    } else {
        (GRID_X + cx as i16 * SLOT, GRID_Y + cy as i16 * SLOT)
    };
    inv::frame(sx, sy, (0xFF, 0xE0, 0x40));
    if carry != AIR {
        draw_icon(sx + 1, sy + 1, carry, 128);
    }
}
