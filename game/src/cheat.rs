//! The CHEATS page, opened from OPTIONS > GAMEPLAY: flight, god mode,
//! the coordinates readout, a full kit, the time of day, the weather and
//! lightning, mob spawning and travel. Java's equivalents are commands
//! (/time, /weather, /summon, /gamemode, /tp), and Java does not mark a
//! world for using them, so neither does VoXide (0.3.0 marked it in the
//! save's world flags; that bit is now written 0 and ignored). Menu code,
//! so it is built for size and kept out of the gameplay loop (MIPS branches
//! reach +/-128 KB and the loop is at the edge).

use crate::*;

/// Health, hunger and breath held full; nothing can kill you.
static mut GOD: bool = false;
/// Hide the whole gameplay HUD (HUD-hide screenshot/building cheat).
static mut HUD_HIDDEN: bool = false;
/// Row selections that live across openings.
static mut TIME_SEL: usize = 1;
static mut MOB_SEL: usize = 0;
static mut WEATHER_SEL: usize = 2;
/// Outcome of the last action, shown under the rows.
static mut MSG: &str = "";

const R_FLY: usize = 0;
const R_GOD: usize = 1;
const R_HUD: usize = 2;
const R_DEATH: usize = 3;
const R_GIVE: usize = 4;
const R_TIME: usize = 5;
const R_TIME_LOCK: usize = 6;
const R_WEATHER: usize = 7;
const R_SPAWN_MOB: usize = 8;
const R_HOME: usize = 9;
const R_INFERNO: usize = 10;
const R_VOID: usize = 11;
const R_OVERWORLD: usize = 12;
const R_KIT: usize = 13;
const R_GAMEMODE: usize = 14;
pub const ROWS: [&str; 15] = [
    "FLY (NO CLIP)",
    "GOD MODE",
    "HIDE HUD",
    "TO DEATH POINT",
    "GIVE EVERYTHING",
    "TIME",
    "LOCK TIME",
    "WEATHER",
    "SPAWN",
    "TO SPAWN POINT",
    "TO INFERNO",
    "TO VOID",
    "TO OVERWORLD",
    "BUILDING KIT",
    "GAME MODE",
];

/// Java's clock: sunrise 0, noon 6,000, sunset 12,000, midnight 18,000
/// (minecraft.wiki/w/Daylight_cycle).
const TIMES: [(&str, i32); 4] = [
    ("SUNRISE", 0),
    ("NOON", 6_000),
    ("SUNSET", 12_000),
    ("MIDNIGHT", 18_000),
];

/// Java's /weather clear, rain and thunder (random durations, weather.rs),
/// and /summon lightning_bolt four blocks ahead of the player.
const WEATHERS: [&str; 4] = ["CLEAR", "RAIN", "THUNDER", "LIGHTNING"];

const MOBS: [(&str, u8); 15] = [
    ("PIG", mob::PIG),
    ("COW", mob::COW),
    ("SHEEP", mob::SHEEP),
    ("CHICKEN", mob::CHICKEN),
    ("ZOMBIE", mob::ZOMBIE),
    ("SKELETON", mob::SKELETON),
    ("SAPPER", mob::SAPPER),
    ("SPIDER", mob::SPIDER),
    ("WRAITH", mob::WRAITH),
    ("WOLF", mob::WOLF),
    ("VILLAGER", mob::VILLAGER),
    ("EMBER", mob::EMBER),
    ("WAILER", mob::WAILER),
    ("CHARRED SK", mob::CHARRED_SK),
    ("DRAGON", mob::DRAGON),
];

/// Items the hotbar cannot select, stocked alongside PLACEABLE.
const MATERIALS: [u8; 21] = [
    COAL_ORE,
    IRON_ORE,
    GOLD_ORE,
    DIAMOND_ORE,
    IRON_INGOT,
    STICK,
    STRING,
    ARROW,
    BONE,
    GUNPOWDER,
    CLAY,
    BREAD,
    RAW_MEAT,
    COOKED_MEAT,
    SUGAR_CANE,
    EMBER_CAP,
    EMBER_ROD,
    VOID_PEARL,
    WAILER_TEAR,
    MAGMA_PASTE,
    POTION_AWKWARD,
];

/// What the gameplay loop has to do for the chosen row, the actions that
/// need its locals (the world clock, the framebuffer for a loading screen).
pub enum Act {
    None,
    /// Set the clock to this point of Java's 24,000-tick day.
    Time(i32),
    /// Cross to this dimension, as a portal would.
    Travel(u8),
    /// Back to the overworld spawn point (the bed, if one was slept in).
    Home,
    /// Back to where the player last died (a cheat-only convenience).
    Death,
}

#[optimize(size)]
pub fn god() -> bool {
    unsafe { GOD }
}

#[optimize(size)]
pub fn hud() -> bool {
    crate::coords_enabled()
}

/// The HUD-hide cheat: suppresses the gameplay HUD stack (keeping menus).
#[optimize(size)]
pub fn hud_hidden() -> bool {
    unsafe { HUD_HIDDEN }
}

/// Everything back to a clean game (a fresh world).
#[optimize(size)]
pub fn reset() {
    unsafe {
        GOD = false;
        HUD_HIDDEN = false;
        TIME_SEL = 1;
        MOB_SEL = 0;
        WEATHER_SEL = 2;
        MSG = "";
    }
}

/// Restore the two session cheat toggles carried by a demo header.
#[optimize(size)]
pub fn restore_flags(god: bool, hud_hidden: bool) {
    unsafe {
        GOD = god;
        HUD_HIDDEN = hud_hidden;
    }
}

/// Keep health, hunger and breath full. Called every sim tick.
#[optimize(size)]
pub fn hold_god(p: &mut Player) {
    p.health = MAX_HEALTH;
    p.food = MAX_FOOD;
    p.air = MAX_AIR;
    p.burn = 0;
}

#[optimize(size)]
fn mark(msg: &'static str) {
    unsafe { MSG = msg };
}

/// PC mouse hover/click over the eight visible cheat rows. Returns the
/// updated selection and whether a row was clicked (the caller injects CROSS).
#[cfg(not(target_arch = "mips"))]
pub fn mouse_hover(sel: usize) -> (usize, bool) {
    let ui = crate::ui_mouse();
    let n = ROWS.len();
    let vis = 8;
    let start = list_window(n, vis, sel);
    let mut new_sel = sel;
    let mut click = false;
    if let Some((mx, my)) = ui.logical() {
        let mut hovered = None;
        let mut j = 0usize;
        while j < vis && start + j < n {
            let y = MENU_ROWS_Y + j as i16 * MENU_ROW_H as i16;
            let by = y - 3;
            if mx >= MENU_BTN_X
                && mx < MENU_BTN_X + MENU_BTN_W
                && my >= by
                && my < by + MENU_BTN_H
            {
                hovered = Some(start + j);
                break;
            }
            j += 1;
        }
        if let Some(i) = hovered {
            if (ui.moved || ui.left || ui.right) && new_sel != i {
                new_sel = i;
                if ui.moved {
                    sfx::blip();
                }
            }
            if ui.left {
                click = true;
            }
        }
    }
    if ui.wheel != 0 && new_sel == sel && !click {
        let delta = if ui.wheel > 0 { -1i32 } else { 1i32 };
        new_sel = ((sel as i32 + delta).rem_euclid(n as i32)) as usize;
        sfx::blip();
    }
    (new_sel, click)
}

/// D-pad LEFT/RIGHT step a choice row, CROSS acts on the selected row.
#[inline(never)]
#[optimize(size)]
pub fn input(pad: ButtonState, prev: ButtonState, sel: usize, player: &mut Player) -> Act {
    if crate::demo_run::recording() {
        // The cheats page is a suspended pause menu; changing simulation state
        // here would not be in the recorded input stream and would desync
        // playback. Active cheats carry over via the demo header flags instead.
        if pad.pressed_since(prev, button::CROSS)
            || pad.pressed_since(prev, button::LEFT)
            || pad.pressed_since(prev, button::RIGHT)
        {
            mark("CHEATS LOCKED WHILE RECORDING");
            sfx::blip();
        }
        return Act::None;
    }
    let dir = if pad.pressed_since(prev, button::LEFT) {
        -1
    } else if pad.pressed_since(prev, button::RIGHT) {
        1
    } else {
        0
    };
    if dir != 0 {
        unsafe {
            if sel == R_TIME {
                TIME_SEL = (TIME_SEL as i32 + dir).rem_euclid(TIMES.len() as i32) as usize;
            } else if sel == R_WEATHER {
                WEATHER_SEL = (WEATHER_SEL as i32 + dir).rem_euclid(WEATHERS.len() as i32) as usize;
            } else if sel == R_SPAWN_MOB {
                MOB_SEL = (MOB_SEL as i32 + dir).rem_euclid(MOBS.len() as i32) as usize;
            }
        }
        sfx::blip();
    }
    if !pad.pressed_since(prev, button::CROSS) {
        return Act::None;
    }
    sfx::confirm();
    match sel {
        R_FLY => {
            player.fly = !player.fly;
            player.vy = 0;
            mark(if player.fly { "FLYING" } else { "WALKING" });
        }
        R_GOD => {
            unsafe { GOD = !GOD };
            mark(if god() { "GOD MODE ON" } else { "GOD MODE OFF" });
        }
        R_HUD => {
            unsafe { HUD_HIDDEN = !HUD_HIDDEN };
            mark(if hud_hidden() { "HUD HIDDEN" } else { "HUD SHOWN" });
        }
        R_TIME_LOCK => {
            let lock = !crate::mode::time_locked();
            crate::mode::set_time_locked(lock);
            mark(if lock { "TIME LOCKED" } else { "TIME RUNNING" });
        }
        R_GIVE => {
            give_all(player);
            mark("KIT GIVEN, DIAMOND GEAR");
        }
        R_KIT => {
            build_kit(player);
            mark("STONE, DOOR, BED, LEVER, DUST...");
        }
        R_GAMEMODE => {
            let creative = !crate::mode::creative();
            crate::mode::set_creative(creative);
            // Normal mode switching is the live virtual catalogue; only a
            // demo snapshot materialises the catalogue into the actual INV.
            crate::mode::set_creative_inv(false);
            if creative {
                player.health = MAX_HEALTH;
                player.food = MAX_FOOD;
                player.air = MAX_AIR;
                player.burn = 0;
            } else {
                player.fly = false;
                player.vy = 0;
            }
            mark(if creative { "CREATIVE" } else { "SURVIVAL" });
        }
        R_TIME => {
            let (name, t) = TIMES[unsafe { TIME_SEL }];
            mark(name);
            return Act::Time(t);
        }
        R_WEATHER => {
            let w = unsafe { WEATHER_SEL };
            if w < 3 {
                weather::command(w as u8);
            } else {
                let sy = sincos::sin_q12(player.yaw);
                let cy = sincos::cos_q12(player.yaw);
                let bx = world_to_block_x(player.x + ((sy * 4 * BLOCK) >> 12));
                let bz = world_to_block_z(player.z + ((cy * 4 * BLOCK) >> 12));
                let by = world::surface_y(bx, bz);
                weather::spawn_bolt(bx * BLOCK + BLOCK / 2, by * BLOCK, bz * BLOCK + BLOCK / 2);
            }
            mark(WEATHERS[w]);
        }
        R_SPAWN_MOB => {
            let (name, kind) = MOBS[unsafe { MOB_SEL }];
            spawn(player, kind);
            mark(name);
        }
        R_HOME => {
            mark("");
            return Act::Home;
        }
        R_DEATH => {
            if crate::last_death().is_some() {
                mark("");
                return Act::Death;
            }
            mark("NO DEATH POINT YET");
        }
        R_INFERNO | R_VOID | R_OVERWORLD => {
            let to = match sel {
                R_INFERNO => world::DIM_INFERNO,
                R_VOID => world::DIM_VOID,
                _ => world::DIM_OVERWORLD,
            };
            if to == world::dimension() {
                unsafe { MSG = "ALREADY HERE" };
            } else {
                mark("");
                return Act::Travel(to);
            }
        }
        _ => {}
    }
    Act::None
}

/// The hotbar laid out for building with the shaped blocks and redstone: stone
/// to stand things on, a door, a bed, a lever, dust, a redstone torch, a piston,
/// TNT and the bow, 64 of each (one bow) and 64 arrows in the pack.
#[optimize(size)]
fn build_kit(p: &mut Player) {
    const KIT: [u8; HOTBAR_VIS] = [STONE, DOOR_C, BED, LEVER, WIRE, RSTORCH, PISTON, TNT, BOW];
    unsafe {
        let mut i = 0;
        while i < KIT.len() {
            STOCK.slots[i] = crate::inventory::ItemStack::new(
                KIT[i],
                if KIT[i] == BOW { 1 } else { 64 },
            );
            i += 1;
        }
        let _ = STOCK.add_stack(crate::inventory::ItemStack::new(ARROW, 64));
        STOCK.set_selected(0);
        p.selected = crate::held_item();
    }
    hotbar_sync(p);
}

/// A full survival-oriented kit in the real 36-slot inventory: diamond tools
/// and armor, utility stacks on the hotbar and common building/redstone/farm
/// stacks in storage. (The old count-per-kind model could stock every kind at
/// once; a real 36-slot inventory cannot hold all 88 kinds.)
#[optimize(size)]
fn give_all(p: &mut Player) {
    unsafe {
        STOCK.clear();
        STOCK.set_selected(0);
        let hotbar: [u8; 9] = [
            crate::TOOL_NONE, // filled with tools below
            crate::TOOL_NONE,
            crate::TOOL_NONE,
            crate::TOOL_NONE,
            TORCH,
            TNT,
            FLINT_STEEL,
            BOW,
            COOKED_MEAT,
        ];
        let _ = hotbar;
        let tools = [
            crate::inventory::tool_item(crate::TOOL_PICK, 4),
            crate::inventory::tool_item(crate::TOOL_AXE, 4),
            crate::inventory::tool_item(crate::TOOL_SHOVEL, 4),
            crate::inventory::tool_item(crate::TOOL_SWORD, 4),
        ];
        let mut i = 0;
        while i < 4 {
            STOCK.slots[i] = crate::inventory::ItemStack::new(tools[i], 1);
            i += 1;
        }
        let util = [TORCH, TNT, FLINT_STEEL, BOW, COOKED_MEAT];
        i = 0;
        while i < util.len() {
            STOCK.slots[4 + i] = crate::inventory::ItemStack::new(
                util[i],
                if util[i] == BOW { 1 } else { 64 },
            );
            i += 1;
        }
        let storage = [
            GRASS, DIRT, STONE, COBBLE, PLANK, WOOD, GLASS, BRICK, OBSIDIAN, SAND, SNOW, WOOL,
            SLAB, STAIRS_N, LADDER, DOOR_C, CRAFT_TABLE, CHEST, FURNACE, SIGN, BED, WIRE,
            RSTORCH, PISTON, SEEDS, ARROW,
        ];
        i = 0;
        while i < storage.len() && i + 9 < crate::inventory::INV_SLOTS {
            STOCK.slots[9 + i] = crate::inventory::ItemStack::new(storage[i], 64);
            i += 1;
        }
        let mut a = 0;
        while a < 4 {
            STOCK.armor[a] = crate::inventory::ItemStack::new(crate::ARMOR0 + 4 + a as u8, 1);
            a += 1;
        }
        let _ = p;
    }
    p.selected = crate::held_item();
    hotbar_sync(p);
}

/// Stand a mob three blocks in front of the player, on the first free
/// height at or above the player's feet.
#[optimize(size)]
fn spawn(p: &Player, kind: u8) {
    if kind == mob::DRAGON {
        mob::spawn_dragon(p.x, p.z);
        return;
    }
    let sy = sincos::sin_q12(p.yaw);
    let cy = sincos::cos_q12(p.yaw);
    let x = p.x + ((sy * 3 * BLOCK) >> 12);
    let z = p.z + ((cy * 3 * BLOCK) >> 12);
    mob::cheat_spawn(kind, x, p.y, z);
}

/// The readout: block coordinates and frames per second.
#[inline(never)]
#[optimize(size)]
pub fn draw_hud(font: &FontAtlas, p: &Player, fps: u32) {
    let mut buf = [0u8; 32];
    let mut n = 0;
    let (bx, by, bz) = (
        world_to_block_x(p.x),
        world_to_block_y(p.y),
        world_to_block_z(p.z),
    );
    for (i, v) in [bx, by, bz].into_iter().enumerate() {
        if i > 0 {
            buf[n] = b' ';
            n += 1;
        }
        n = put_int(&mut buf, n, v);
    }
    let xyz = unsafe { core::str::from_utf8_unchecked(&buf[..n]) };
    ui_text(font, 6, 30, "XYZ", (0xE0, 0xE0, 0x60));
    ui_text(font, 38, 30, xyz, (0xE0, 0xE0, 0x60));
    let mut fb = [0u8; 4];
    let k = put_int(&mut fb, 0, fps as i32);
    ui_text(font, 6, 40, "FPS", (0xE0, 0xE0, 0x60));
    ui_text(
        font,
        38,
        40,
        unsafe { core::str::from_utf8_unchecked(&fb[..k]) },
        (0xE0, 0xE0, 0x60),
    );
}

/// Append `v` in decimal at `n`; returns the new length.
#[optimize(size)]
fn put_int(buf: &mut [u8], n: usize, v: i32) -> usize {
    let mut digits = [0u8; psx_math::fmt::I32_DEC_MAX];
    let s = psx_math::fmt::i32_dec(&mut digits, v).as_bytes();
    buf[n..n + s.len()].copy_from_slice(s);
    n + s.len()
}

#[inline(never)]
#[optimize(size)]
pub fn draw(font: &FontAtlas, sel: usize, player: &Player) {
    menu_frame(font, "CHEATS");
    let mut hx = hint_item(font, MENU_TEXT_X, MENU_HINT_Y, "X", PS_CROSS, "DO");
    hx = hint_item(font, hx, MENU_HINT_Y, "< >", PS_KEY, "CHOOSE");
    hint_item(font, hx, MENU_HINT_Y, "O", PS_CIRCLE, "BACK");
    let n = ROWS.len();
    let vis = 8;
    let start = list_window(n, vis, sel);
    menu_scroll_hint(font, n, vis, start, MENU_HINT_X, MENU_ROWS_Y);
    let mut j = 0;
    while j < vis && start + j < n {
        let i = start + j;
        let y = menu_row(j, i == sel);
        let color = if i == sel { MC_LABEL_SEL } else { MC_LABEL };
        ui_text(font, MENU_TEXT_X, y, ROWS[i], color);
        let on = match i {
            R_FLY => Some(player.fly),
            R_GOD => Some(god()),
            R_HUD => Some(hud_hidden()),
            R_TIME_LOCK => Some(crate::mode::time_locked()),
            _ => None,
        };
        if let Some(on) = on {
            let (label, tint) = if on {
                ("ON", (0x70, 0xE0, 0x70))
            } else {
                ("OFF", MC_LABEL_OFF)
            };
            ui_text(font, 230, y, label, tint);
        } else if i == R_TIME || i == R_WEATHER || i == R_SPAWN_MOB || i == R_GAMEMODE {
            let v = if i == R_GAMEMODE {
                if crate::mode::creative() { "CREATIVE" } else { "SURVIVAL" }
            } else if i == R_TIME {
                TIMES[unsafe { TIME_SEL }].0
            } else if i == R_WEATHER {
                WEATHERS[unsafe { WEATHER_SEL }]
            } else {
                MOBS[unsafe { MOB_SEL }].0
            };
            ui_text(font, 278 - v.len() as i16 * 8, y, v, (0x70, 0xE0, 0x70));
        }
        j += 1;
    }
    let msg = unsafe { MSG };
    if !msg.is_empty() {
        draw_centered(font, 170, msg, (0xF0, 0xE0, 0x80));
    }
}
