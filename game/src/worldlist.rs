//! The unified WORLDS screen: saved worlds (with names) plus CREATE NEW WORLD,
//! and the create screen with name, seed and world options. The 128x128 size
//! choice is a leftover from the abandoned finite-region experiment; the
//! supported direction is the endless streaming world with RESET CHUNK... to
//! reset edits in loaded chunks.

use crate::save::NAME_BYTES;
use crate::*;
use crate::osk::{Action as OskAction, Direction, Keyboard};

/// What the worlds menu chose.
pub enum Action {
    None,
    Load(u8),
    Create(WorldCreate),
    /// A hidden recorded demo picked from the Triangle DEMOS list.
    PlayDemo(u8),
}

/// Last world loaded or saved this session, so the list opens on it.
static mut LAST_SLOT: i16 = -1;

#[optimize(size)]
pub fn note_world(slot: u8) {
    unsafe { LAST_SLOT = slot as i16 };
}

pub struct WorldCreate {
    pub name: [u8; NAME_BYTES],
    pub seed: i32,
    pub regions: u8,
    pub flags: u8,
}

const MODES: [(u8, &str); 2] = [(0, "ENDLESS"), (1, "128 X 128")];
const GAME_MODES: [&str; 2] = ["SURVIVAL", "CREATIVE"];
const DIFFICULTIES: [&str; 2] = ["NORMAL", "PEACEFUL"];
const WORLD_TYPES: [&str; 3] = ["NORMAL", "FLAT", "SKY ISLANDS"];

#[optimize(size)]
fn text(font: &FontAtlas, y: i16, line: &str, color: (u8, u8, u8)) {
    let x = (SCREEN_W as i16 - line.len() as i16 * 8) / 2;
    crate::text_now(font, x, y, line, color);
}

/// Put the "reading card" notice on screen before the synchronous card walk
/// that fills the WORLDS list, so the title does not just freeze silently.
#[inline(never)]
#[optimize(size)]
fn show_card_reading(font: &FontAtlas, fb: &mut screen::Screen) {
    crate::settle_gpu();
    gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 0x18, 0x14, 0x10);
    text(font, 108, "READING THE MEMORY CARD IN SLOT 1...", (0xF0, 0xF0, 0xF0));
    crate::draw_brightness_now();
    gpu::draw_sync();
    fb.swap();
}

#[optimize(size)]
fn put_dec(buf: &mut [u8], at: &mut usize, v: usize) {
    let mut digits = [0u8; psx_math::fmt::I32_DEC_MAX];
    let s = psx_math::fmt::i32_dec(&mut digits, v as i32).as_bytes();
    let mut i = 0;
    while i < s.len() {
        buf[*at] = s[i];
        *at += 1;
        i += 1;
    }
}

#[optimize(size)]
fn put_bytes(buf: &mut [u8], at: &mut usize, bytes: &[u8]) {
    let mut i = 0;
    while i < bytes.len() {
        buf[*at] = bytes[i];
        *at += 1;
        i += 1;
    }
}

#[optimize(size)]
fn name_str(name: &[u8; NAME_BYTES]) -> &str {
    let mut n = NAME_BYTES;
    while n > 0 && (name[n - 1] == b' ' || name[n - 1] == 0) {
        n -= 1;
    }
    if n == 0 {
        return "WORLD";
    }
    unsafe { core::str::from_utf8_unchecked(&name[..n]) }
}

#[optimize(size)]
fn allowed_name(c: u8) -> bool {
    (0x20..=0x7E).contains(&c)
}

#[optimize(size)]
fn allowed_seed(c: u8) -> bool {
    c == b'-' || c.is_ascii_digit()
}

#[optimize(size)]
fn seed_value(bytes: &[u8], entropy: i32) -> Result<i32, ()> {
    if bytes.is_empty() {
        return Ok(entropy);
    }
    let (neg, start) = if bytes[0] == b'-' {
        (true, 1)
    } else {
        (false, 0)
    };
    if start >= bytes.len() {
        return Err(());
    }
    let mut v: i32 = 0;
    let mut i = start;
    while i < bytes.len() {
        let d = bytes[i];
        if !d.is_ascii_digit() {
            return Err(());
        }
        v = v.checked_mul(10).ok_or(())?;
        v = v.checked_add((d - b'0') as i32).ok_or(())?;
        i += 1;
    }
    if neg {
        v.checked_neg().ok_or(())
    } else {
        Ok(v)
    }
}

/// Edit one text field with the on-screen keyboard; returns None on cancel.
#[optimize(size)]
fn edit_field(
    font: &FontAtlas,
    fb: &mut screen::Screen,
    label: &str,
    initial: &[u8],
    max: usize,
    allowed: fn(u8) -> bool,
) -> Option<([u8; 12], usize)> {
    let mut buf = [0u8; 12];
    let mut len = initial.len().min(max);
    let mut i = 0;
    while i < len {
        buf[i] = initial[i];
        i += 1;
    }
    let mut kb = Keyboard::new();
    let mut prev = poll_pad().buttons;
    let (mut rl, mut rr, mut ru, mut rd) = (0u16, 0u16, 0u16, 0u16);
    #[cfg(not(target_arch = "mips"))]
    psx_io::ui::set_text_mode(true);
    loop {
        sfx::tick();
        music::tick();
        let pad = poll_pad().buttons;
        #[cfg(not(target_arch = "mips"))]
        loop {
            let code = psx_io::ui::take_text();
            if code == 0 {
                break;
            }
            match code {
                8 => {
                    if len > 0 {
                        len -= 1;
                        sfx::blip();
                    }
                }
                10 => {
                    psx_io::ui::set_text_mode(false);
                    sfx::confirm();
                    return Some((buf, len));
                }
                27 => {
                    psx_io::ui::set_text_mode(false);
                    sfx::blip();
                    return None;
                }
                c if (0x20..=0x7E).contains(&c) => {
                    if allowed(c as u8) && len < max {
                        buf[len] = c as u8;
                        len += 1;
                        sfx::blip();
                    }
                }
                _ => {}
            }
        }
        if pad.pressed_since(prev, button::CIRCLE) {
            #[cfg(not(target_arch = "mips"))]
            psx_io::ui::set_text_mode(false);
            sfx::blip();
            return None;
        }
        if crate::nav_repeat(pad.is_held(button::LEFT), &mut rl) {
            kb.step(Direction::Left);
            sfx::blip();
        }
        if crate::nav_repeat(pad.is_held(button::RIGHT), &mut rr) {
            kb.step(Direction::Right);
            sfx::blip();
        }
        if crate::nav_repeat(pad.is_held(button::UP), &mut ru) {
            kb.step(Direction::Up);
            sfx::blip();
        }
        if crate::nav_repeat(pad.is_held(button::DOWN), &mut rd) {
            kb.step(Direction::Down);
            sfx::blip();
        }
        let action = if pad.pressed_since(prev, button::CROSS) {
            Some(kb.activate())
        } else {
            kb.shortcut(pad, prev)
        };
        if let Some(action) = action {
            match action {
                OskAction::Insert(c) => {
                    if allowed(c) && len < max {
                        buf[len] = c;
                        len += 1;
                    }
                    sfx::blip();
                }
                OskAction::Backspace => {
                    if len > 0 {
                        len -= 1;
                    }
                    sfx::blip();
                }
                OskAction::Commit => {
                    #[cfg(not(target_arch = "mips"))]
                    psx_io::ui::set_text_mode(false);
                    return Some((buf, len));
                }
                OskAction::None => sfx::blip(),
            }
        }
        prev = pad;
        let white = (0xF0, 0xF0, 0xF0);
        gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 0x18, 0x14, 0x10);
        text(font, 28, label, white);
        let mut shown = [0u8; 13];
        let mut sn = 0;
        put_bytes(&mut shown, &mut sn, &buf[..len]);
        shown[sn] = b'_';
        sn += 1;
        let val = unsafe { core::str::from_utf8_unchecked(&shown[..sn]) };
        text(font, 52, val, white);
        kb.draw(font, "X: TYPE  O: CANCEL  []: DEL");
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}

/// The CREATE NEW WORLD form.
#[inline(never)]
#[optimize(size)]
fn create_screen(font: &FontAtlas, fb: &mut screen::Screen, entropy: i32) -> Option<WorldCreate> {
    let mut name = *b"WORLD   ";
    let mut seed = [0u8; 12];
    let mut seed_len = 0usize;
    let mut game_mode = 0usize;
    let mut difficulty = 0usize;
    let mut world_type = 0usize;
    let mut size = 0usize;
    let mut sel = 0usize;
    let mut error = false;
    let mut prev = poll_pad().buttons;
    loop {
        sfx::tick();
        music::tick();
        #[cfg(not(target_arch = "mips"))]
        crate::ui_poll_mouse(true);
        let mut pad = poll_pad().buttons;
        #[cfg(not(target_arch = "mips"))]
        {
            let ui = crate::ui_mouse();
            if let Some((mx, my)) = ui.logical() {
                let mut hit = None;
                if mx >= 30 && mx < 294 {
                    let mut r = 0usize;
                    while r < 6 {
                        let y = 30 + r as i16 * 16;
                        if my >= y - 3 && my < y + 8 {
                            hit = Some(r);
                            break;
                        }
                        r += 1;
                    }
                    if my >= 133 && my < 146 {
                        hit = Some(6);
                    } else if my >= 153 && my < 166 {
                        hit = Some(7);
                    }
                }
                if let Some(r) = hit {
                    if (ui.moved || ui.left || ui.right) && sel != r {
                        sel = r;
                        error = false;
                        sfx::blip();
                    }
                    if ui.left {
                        pad = ButtonState::from_bits(pad.bits() | button::CROSS);
                    }
                    if ui.right {
                        pad = ButtonState::from_bits(pad.bits() | button::CIRCLE);
                    }
                } else if ui.right {
                    pad = ButtonState::from_bits(pad.bits() | button::CIRCLE);
                }
                if ui.wheel > 0 {
                    sel = if sel == 0 { 7 } else { sel - 1 };
                    error = false;
                    sfx::blip();
                } else if ui.wheel < 0 {
                    sel = (sel + 1) % 8;
                    error = false;
                    sfx::blip();
                }
            } else if ui.right {
                pad = ButtonState::from_bits(pad.bits() | button::CIRCLE);
            }
        }
        if pad.pressed_since(prev, button::CIRCLE) {
            sfx::blip();
            return None;
        }
        if pad.pressed_since(prev, button::UP) {
            sel = if sel == 0 { 7 } else { sel - 1 };
            error = false;
            sfx::blip();
        }
        if pad.pressed_since(prev, button::DOWN) {
            sel = (sel + 1) % 8;
            error = false;
            sfx::blip();
        }
        let left = pad.pressed_since(prev, button::LEFT);
        let right = pad.pressed_since(prev, button::RIGHT);
        if (left || right) && (2..=5).contains(&sel) {
            let flip = |v: &mut usize| {
                if left && !right {
                    *v = 1 - *v;
                } else if right && !left {
                    *v = 1 - *v;
                }
            };
            match sel {
                2 => flip(&mut size),
                3 => {
                    let n = WORLD_TYPES.len();
                    if left && !right {
                        world_type = (world_type + n - 1) % n;
                    } else if right && !left {
                        world_type = (world_type + 1) % n;
                    }
                }
                4 => flip(&mut difficulty),
                _ => flip(&mut game_mode),
            }
            error = false;
            sfx::blip();
        }
        if pad.pressed_since(prev, button::CROSS) {
            match sel {
                0 => {
                    let mut n = NAME_BYTES;
                    while n > 0 && name[n - 1] == b' ' {
                        n -= 1;
                    }
                    if let Some((b, len)) = edit_field(font, fb, "WORLD NAME (8 CHARS)", &name[..n], NAME_BYTES, allowed_name) {
                        name = [b' '; NAME_BYTES];
                        let mut i = 0;
                        while i < len {
                            name[i] = b[i];
                            i += 1;
                        }
                    }
                    prev = poll_pad().buttons;
                    continue;
                }
                1 => {
                    if let Some((b, len)) = edit_field(font, fb, "SEED (BLANK = RANDOM)", &seed[..seed_len], 11, allowed_seed) {
                        seed = b;
                        seed_len = len;
                    }
                    error = false;
                    prev = poll_pad().buttons;
                    continue;
                }
                2 => size = 1 - size,
                3 => world_type = (world_type + 1) % WORLD_TYPES.len(),
                4 => difficulty = 1 - difficulty,
                5 => game_mode = 1 - game_mode,
                6 => match seed_value(&seed[..seed_len], entropy) {
                    Ok(v) => {
                        let (regions, _) = MODES[size];
                        let mut flags = 0u8;
                        if game_mode == 1 {
                            flags |= mode::FLAG_CREATIVE;
                        }
                        if difficulty == 1 {
                            flags |= mode::FLAG_PEACEFUL;
                        }
                        if world_type == 1 {
                            flags |= mode::FLAG_FLAT;
                        } else if world_type == 2 {
                            flags |= mode::FLAG_SKY;
                        }
                        return Some(WorldCreate {
                            name,
                            seed: v,
                            regions,
                            flags,
                        });
                    }
                    Err(()) => error = true,
                },
                _ => return None,
            }
            sfx::blip();
        }
        prev = pad;

        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 0x18, 0x14, 0x10);
        text(font, 8, "CREATE NEW WORLD", white);
        let mut line = [0u8; 32];
        let row_y = |r: usize| 30i16 + r as i16 * 16;
        let mut put_row = |r: usize, label: &[u8], value: &[u8]| {
            let mut n = 0;
            put_bytes(&mut line, &mut n, label);
            put_bytes(&mut line, &mut n, value);
            let s = unsafe { core::str::from_utf8_unchecked(&line[..n]) };
            let y = row_y(r);
            if sel == r {
                crate::rect_now(34, y - 3, 252, 11, 0x40, 0x70, 0xE0);
            }
            crate::text_now(font, 42, y, s, if sel == r { white } else { grey });
        };
        put_row(0, b"NAME: ", name_str(&name).as_bytes());
        let seed_s: &[u8] = if seed_len == 0 {
            b"RANDOM"
        } else {
            &seed[..seed_len]
        };
        put_row(1, b"SEED: ", seed_s);
        put_row(2, b"WORLD SIZE: ", MODES[size].1.as_bytes());
        put_row(3, b"WORLD TYPE: ", WORLD_TYPES[world_type].as_bytes());
        put_row(4, b"DIFFICULTY: ", DIFFICULTIES[difficulty].as_bytes());
        put_row(5, b"GAME MODE: ", GAME_MODES[game_mode].as_bytes());

        let button_y = 136i16;
        if sel == 6 {
            crate::rect_now(34, button_y - 3, 252, 13, 0x40, 0x70, 0xE0);
        }
        text(font, button_y, "CREATE WORLD", if sel == 6 { white } else { grey });
        if sel == 7 {
            crate::rect_now(34, button_y + 17, 252, 13, 0x40, 0x70, 0xE0);
        }
        text(font, button_y + 20, "BACK", if sel == 7 { white } else { grey });
        if error {
            text(font, 180, "SEED MUST BE A NUMBER", amber);
        }
        text(font, 224, "X: SELECT   O: BACK", white);
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}

/// Two metadata lines for the highlighted save, drawn under the scrolling list.
#[inline(never)]
#[optimize(size)]
fn draw_details(font: &FontAtlas, e: &save::WorldEntry) {
    let white = (0xF0, 0xF0, 0xF0);
    let grey = (0x90, 0x90, 0x98);
    let amber = (0xFF, 0xD0, 0x60);
    let mut l1 = [0u8; 40];
    let mut n1 = 0;
    put_bytes(&mut l1, &mut n1, if e.flags & mode::FLAG_CREATIVE != 0 { b"CREATIVE" } else { b"SURVIVAL" });
    put_bytes(&mut l1, &mut n1, b"  ");
    if e.flags & mode::FLAG_FLAT != 0 {
        put_bytes(&mut l1, &mut n1, b"FLAT");
    } else if e.flags & mode::FLAG_SKY != 0 {
        put_bytes(&mut l1, &mut n1, b"SKY ISLANDS");
    } else {
        put_bytes(&mut l1, &mut n1, b"NORMAL WORLD");
    }
    put_bytes(&mut l1, &mut n1, b"  ");
    put_bytes(&mut l1, &mut n1, if e.flags & mode::FLAG_PEACEFUL != 0 { b"PEACEFUL" } else { b"NORMAL" });
    let s1 = unsafe { core::str::from_utf8_unchecked(&l1[..n1]) };
    text(font, 162, s1, amber);
    let mut l2 = [0u8; 40];
    let mut n2 = 0;
    put_bytes(&mut l2, &mut n2, b"DAY ");
    put_dec(&mut l2, &mut n2, (e.day / DAY_LEN) as usize);
    put_bytes(&mut l2, &mut n2, b"  EDITS ");
    put_dec(&mut l2, &mut n2, e.edits as usize);
    put_bytes(&mut l2, &mut n2, b"/4096  ");
    put_bytes(
        &mut l2,
        &mut n2,
        match e.dim {
            1 => b"INFERNO",
            2 => b"VOID",
            _ => b"OVERWORLD",
        },
    );
    let s2 = unsafe { core::str::from_utf8_unchecked(&l2[..n2]) };
    text(font, 176, s2, white);
    let _ = grey;
}

/// Reload the card's world list after a delete/copy and keep the selection valid.
#[inline(never)]
#[optimize(size)]
fn reload_worlds(
    font: &FontAtlas,
    fb: &mut screen::Screen,
    list: &mut save::Worlds,
    sel: &mut usize,
    extra: usize,
) {
    show_card_reading(font, fb);
    *list = save::worlds();
    if *sel >= list.count + extra {
        *sel = (list.count + extra).saturating_sub(1);
    }
}

/// Run a world copy to completion behind the memory-card screen. Returns
/// None when the copy succeeded, otherwise the message to show.
#[inline(never)]
#[optimize(size)]
fn copy_screen(font: &FontAtlas, fb: &mut screen::Screen, slot: u8) -> Option<&'static str> {
    if let Some(msg) = save::copy_world(slot) {
        return Some(msg);
    }
    loop {
        sfx::tick();
        music::tick();
        if let Some(msg) = save::copy_poll() {
            crate::clear_saving_screen();
            return if msg.is_empty() { None } else { Some(msg) };
        }
        crate::present_saving(fb, font);
    }
}

/// Open the worlds menu. With `allow_create`, the first row creates a new
/// world; saved worlds load on Cross, copy/backup on Select and delete on Square.
#[inline(never)]
#[optimize(size)]
pub fn menu(font: &FontAtlas, fb: &mut screen::Screen, entropy: i32, allow_create: bool) -> Action {
    crate::settle_gpu();
    show_card_reading(font, fb);
    let mut list = save::worlds();
    let mut sel = 0usize;
    {
        let preferred = save::current_slot().map(|s| s as i16).unwrap_or(unsafe { LAST_SLOT });
        if preferred >= 0 {
            let mut i = 0usize;
            while i < list.count {
                if list.entries[i].slot as i16 == preferred {
                    sel = i + (allow_create as usize);
                    break;
                }
                i += 1;
            }
        }
    }
    let mut confirm = false;
    let mut failed = false;
    let mut notice: &'static str = "";
    let mut prev = poll_pad().buttons;
    loop {
        let create_rows = allow_create as usize;
        let rows = list.count + create_rows;
        if rows == 0 {
            return Action::None;
        }
        if sel >= rows {
            sel = rows - 1;
        }
        sfx::tick();
        music::tick();
        #[cfg(not(target_arch = "mips"))]
        crate::ui_poll_mouse(true);
        let pad = poll_pad().buttons;
        #[cfg(not(target_arch = "mips"))]
        let (mouse_cross, mouse_back, mouse_demos) = {
            let ui = crate::ui_mouse();
            let mut mcross = false;
            let mut mback = false;
            let mut mdemos = false;
            if confirm {
                if ui.right {
                    mback = true;
                }
            } else if let Some((mx, my)) = ui.logical() {
                let vis = 10usize;
                let top = if sel >= vis { sel + 1 - vis } else { 0 };
                let mut hit = None;
                if mx >= 24 && mx < 296 {
                    let mut r = top;
                    while r < rows && r < top + vis {
                        let y = 30 + (r - top) as i16 * 11;
                        if my >= y - 2 && my < y + 8 {
                            hit = Some(r);
                            break;
                        }
                        r += 1;
                    }
                }
                if let Some(r) = hit {
                    if (ui.moved || ui.left || ui.right) && sel != r {
                        sel = r;
                        notice = "";
                        sfx::blip();
                    }
                    if ui.left {
                        mcross = true;
                    }
                    if ui.right {
                        mback = true;
                    }
                } else {
                    if ui.left && rows > 0 && my >= 208 && my < 228 && mx >= 20 && mx < 300 {
                        mdemos = true;
                    }
                    if ui.right {
                        mback = true;
                    }
                }
                if ui.wheel > 0 && rows > 0 {
                    sel = if sel == 0 { rows - 1 } else { sel - 1 };
                    notice = "";
                    sfx::blip();
                } else if ui.wheel < 0 && rows > 0 {
                    sel = (sel + 1) % rows;
                    notice = "";
                    sfx::blip();
                }
            } else if ui.right {
                mback = true;
            }
            (mcross, mback, mdemos)
        };
        #[cfg(target_arch = "mips")]
        let (mouse_cross, mouse_back, mouse_demos) = (false, false, false);
        if confirm {
            if pad.pressed_since(prev, button::CIRCLE) || mouse_back {
                confirm = false;
                failed = false;
                notice = "";
                sfx::blip();
            } else if pad.pressed_since(prev, button::CROSS) {
                let slot = list.entries[sel - create_rows].slot;
                if save::delete_world(slot) {
                    confirm = false;
                    failed = false;
                    notice = "";
                    reload_worlds(font, fb, &mut list, &mut sel, create_rows);
                    sfx::blip();
                } else {
                    failed = true;
                    sfx::blip();
                }
            }
        } else if pad.pressed_since(prev, button::CIRCLE) || mouse_back {
            sfx::blip();
            return Action::None;
        } else if pad.pressed_since(prev, button::UP) {
            sel = if sel == 0 { rows - 1 } else { sel - 1 };
            notice = "";
            sfx::blip();
        } else if pad.pressed_since(prev, button::DOWN) {
            sel = (sel + 1) % rows;
            notice = "";
            sfx::blip();
        } else if pad.pressed_since(prev, button::TRIANGLE) || mouse_demos {
            notice = "";
            if let Some(slot) = demos_menu(font, fb) {
                sfx::confirm();
                return Action::PlayDemo(slot);
            }
            prev = poll_pad().buttons;
            reload_worlds(font, fb, &mut list, &mut sel, create_rows);
            continue;
        } else if pad.pressed_since(prev, button::CROSS) || mouse_cross {
            notice = "";
            if allow_create && sel == 0 {
                if let Some(w) = create_screen(font, fb, entropy) {
                    sfx::confirm();
                    return Action::Create(w);
                }
                prev = poll_pad().buttons;
                continue;
            }
            let slot = list.entries[sel - create_rows].slot;
            return Action::Load(slot);
        } else if pad.pressed_since(prev, button::SELECT) && (!allow_create || sel > 0) {
            let slot = list.entries[sel - create_rows].slot;
            failed = false;
            match copy_screen(font, fb, slot) {
                None => {
                    notice = "COPIED";
                    reload_worlds(font, fb, &mut list, &mut sel, create_rows);
                    sfx::confirm();
                }
                Some(msg) => {
                    notice = msg;
                    sfx::blip();
                }
            }
        } else if pad.pressed_since(prev, button::SQUARE) && (!allow_create || sel > 0) {
            confirm = true;
            failed = false;
            notice = "";
            sfx::blip();
        }
        prev = pad;

        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 0x18, 0x14, 0x10);
        if confirm {
            let name = name_str(&list.entries[sel - create_rows].name);
            let mut line = [0u8; 32];
            let mut n = 0;
            put_bytes(&mut line, &mut n, b"DELETE ");
            put_bytes(&mut line, &mut n, name.as_bytes());
            put_bytes(&mut line, &mut n, b"?");
            let title = unsafe { core::str::from_utf8_unchecked(&line[..n]) };
            text(font, 48, title, white);
            text(font, 80, "THIS CANNOT BE UNDONE.", amber);
            if failed {
                text(font, 104, "COULD NOT DELETE.", amber);
            }
            text(font, 190, "X: DELETE", white);
            text(font, 202, "O: BACK", white);
        } else {
            text(font, 12, "WORLDS", white);
            let vis = 10usize;
            let top = if sel >= vis { sel + 1 - vis } else { 0 };
            let mut r = top;
            while r < rows && r < top + vis {
                let y = 30 + (r - top) as i16 * 11;
                if r == sel {
                    crate::rect_now(34, y - 2, 252, 10, 0x40, 0x70, 0xE0);
                }
                if allow_create && r == 0 {
                    crate::text_now(
                        font,
                        42,
                        y,
                        "CREATE NEW WORLD",
                        if r == sel { white } else { grey },
                    );
                } else {
                    let slot = r - create_rows;
                    let e = &list.entries[slot];
                    let mut line = [0u8; 32];
                    let mut n = 0;
                    let num = e.slot as usize + 1;
                    line[n] = b'0' + (num / 10) as u8;
                    line[n + 1] = b'0' + (num % 10) as u8;
                    line[n + 2] = b' ';
                    n += 3;
                    put_bytes(&mut line, &mut n, name_str(&e.name).as_bytes());
                    let left = unsafe { core::str::from_utf8_unchecked(&line[..n]) };
                    let color = if r == sel { white } else { grey };
                    crate::text_now(font, 42, y, left, color);
                    let mut right = [0u8; 16];
                    let mut rn = 0;
                    put_dec(&mut right, &mut rn, e.blocks as usize);
                    put_bytes(&mut right, &mut rn, b" BLOCKS");
                    let right = unsafe { core::str::from_utf8_unchecked(&right[..rn]) };
                    crate::text_now(font, 278 - rn as i16 * 8, y, right, color);
                }
                r += 1;
            }
            if rows > vis {
                let mark = if top > 0 && top + vis < rows {
                    "^v"
                } else if top > 0 {
                    "^"
                } else {
                    "v"
                };
                crate::text_now(font, 292, 36, mark, grey);
            }
            // Metadata for the highlighted save.
            if !(allow_create && sel == 0) && rows > 0 {
                draw_details(font, &list.entries[sel - create_rows]);
            }
            if !notice.is_empty() {
                text(font, 148, notice, amber);
            }
            if allow_create && sel == 0 {
                text(font, 224, "X: CREATE  O: BACK", white);
            } else if rows == 0 {
                text(font, 100, "NO SAVE ON THIS CARD", grey);
                text(font, 224, "O: BACK", white);
            } else {
                text(font, 212, "TRIANGLE: DEMOS", grey);
                text(font, 224, "X:LOAD []:DEL SEL:COPY O:BACK", white);
            }
        }
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}

/// Hidden demo list: Triangle from WORLDS. Cross plays a valid demo, Square
/// deletes one with confirmation, Circle backs out.
#[inline(never)]
#[optimize(size)]
fn demos_menu(font: &FontAtlas, fb: &mut screen::Screen) -> Option<u8> {
    show_card_reading(font, fb);
    let mut list = save::demos();
    let mut sel = 0usize;
    let mut confirm = false;
    let mut failed = false;
    let mut prev = poll_pad().buttons;
    loop {
        if sel >= list.count && sel != 0 {
            sel = list.count - 1;
        }
        sfx::tick();
        music::tick();
        #[cfg(not(target_arch = "mips"))]
        crate::ui_poll_mouse(true);
        let pad = poll_pad().buttons;
        #[cfg(not(target_arch = "mips"))]
        let (mouse_cross, mouse_back) = {
            let ui = crate::ui_mouse();
            let mut mcross = false;
            let mut mback = false;
            if confirm {
                if ui.right {
                    mback = true;
                }
            } else if let Some((mx, my)) = ui.logical() {
                if list.count != 0 && mx >= 20 && mx < 300 {
                    let vis = 11usize;
                    let top = if sel >= vis { sel + 1 - vis } else { 0 };
                    let mut r = top;
                    while r < list.count && r < top + vis {
                        let y = 30 + (r - top) as i16 * 11;
                        if my >= y - 2 && my < y + 8 {
                            if (ui.moved || ui.left || ui.right) && sel != r {
                                sel = r;
                                sfx::blip();
                            }
                            if ui.left {
                                mcross = true;
                            }
                            if ui.right {
                                mback = true;
                            }
                            break;
                        }
                        r += 1;
                    }
                    if ui.wheel > 0 {
                        sel = if sel == 0 { list.count - 1 } else { sel - 1 };
                        sfx::blip();
                    } else if ui.wheel < 0 {
                        sel = (sel + 1) % list.count;
                        sfx::blip();
                    }
                }
                if mcross == false && ui.right {
                    mback = true;
                }
            } else if ui.right {
                mback = true;
            }
            (mcross, mback)
        };
        #[cfg(target_arch = "mips")]
        let (mouse_cross, mouse_back) = (false, false);
        if confirm {
            if pad.pressed_since(prev, button::CIRCLE) || mouse_back {
                confirm = false;
                failed = false;
                sfx::blip();
            } else if pad.pressed_since(prev, button::CROSS) {
                if save::delete_demo(list.entries[sel].slot) {
                    confirm = false;
                    failed = false;
                    show_card_reading(font, fb);
                    list = save::demos();
                } else {
                    failed = true;
                }
                sfx::blip();
            }
        } else if pad.pressed_since(prev, button::CIRCLE) || mouse_back {
            sfx::blip();
            return None;
        } else if list.count != 0 {
            if pad.pressed_since(prev, button::UP) {
                sel = if sel == 0 { list.count - 1 } else { sel - 1 };
                sfx::blip();
            } else if pad.pressed_since(prev, button::DOWN) {
                sel = (sel + 1) % list.count;
                sfx::blip();
            } else if pad.pressed_since(prev, button::CROSS) || mouse_cross {
                if list.entries[sel].valid {
                    return Some(list.entries[sel].slot);
                }
                sfx::blip();
            } else if pad.pressed_since(prev, button::SQUARE) {
                confirm = true;
                failed = false;
                sfx::blip();
            }
        }
        prev = pad;
        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 0x18, 0x14, 0x10);
        if confirm && list.count != 0 {
            let e = &list.entries[sel];
            let mut line = [0u8; 32];
            let mut n = 0;
            put_bytes(&mut line, &mut n, b"DELETE DEMO ");
            put_bytes(&mut line, &mut n, name_str(&e.name).as_bytes());
            put_bytes(&mut line, &mut n, b"?");
            let title = unsafe { core::str::from_utf8_unchecked(&line[..n]) };
            text(font, 48, title, white);
            text(font, 80, "THIS CANNOT BE UNDONE.", amber);
            if failed {
                text(font, 104, "COULD NOT DELETE.", amber);
            }
            text(font, 190, "X: DELETE", white);
            text(font, 202, "O: BACK", white);
        } else {
            text(font, 12, "DEMOS", white);
            if list.count == 0 {
                text(font, 100, "NO DEMOS ON THIS CARD", grey);
            } else {
                let vis = 11usize;
                let top = if sel >= vis { sel + 1 - vis } else { 0 };
                let mut r = top;
                while r < list.count && r < top + vis {
                    let y = 30 + (r - top) as i16 * 11;
                    if r == sel {
                        rect_now(24, y - 2, 272, 10, 0x40, 0x70, 0xE0);
                    }
                    let e = &list.entries[r];
                    let mut left = [0u8; 24];
                    let mut n = 0;
                    put_dec(&mut left, &mut n, e.slot as usize + 1);
                    put_bytes(&mut left, &mut n, b" ");
                    if e.valid {
                        put_bytes(&mut left, &mut n, name_str(&e.name).as_bytes());
                    } else {
                        put_bytes(&mut left, &mut n, b"BAD DEMO");
                    }
                    let left = unsafe { core::str::from_utf8_unchecked(&left[..n]) };
                    text_now(font, 30, y, left, if r == sel { white } else { grey });
                    let mut right = [0u8; 24];
                    let mut rn = 0;
                    if e.valid {
                        put_dec(&mut right, &mut rn, (e.sim_ticks / 60) as usize);
                        put_bytes(&mut right, &mut rn, b"S ");
                    }
                    put_dec(&mut right, &mut rn, e.blocks as usize);
                    put_bytes(&mut right, &mut rn, b"B");
                    let right = unsafe { core::str::from_utf8_unchecked(&right[..rn]) };
                    text_now(font, 296 - rn as i16 * 8, y, right, if r == sel { white } else { grey });
                    r += 1;
                }
            }
            text(font, 224, "X: PLAY  []: DELETE  O: BACK", white);
        }
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}

/// Pick a saved world to load, or None to back out (the in-game menu path).
#[optimize(size)]
pub fn pick_load(font: &FontAtlas, fb: &mut screen::Screen) -> Option<u8> {
    match menu(font, fb, 0, false) {
        Action::Load(slot) => Some(slot),
        _ => None,
    }
}
