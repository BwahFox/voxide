//! F2 PC settings overlay: host-rendered menu for video/enhancement options,
//! controls/mouse settings, and keyboard rebinding. Drawn over the last
//! presented frame while the game thread is paused at the frame boundary.

use crate::{Config, RenderMode, KEY_ACTIONS, KEY_ACTION_NAMES, DEFAULT_BINDINGS};

pub const PAGES: usize = 3;
pub const PAGE_VIDEO: usize = 0;
pub const PAGE_CONTROLS: usize = 1;
pub const PAGE_KEYS: usize = 2;

pub const VIDEO_ROWS: usize = 8;
pub const CONTROL_ROWS: usize = 4;
pub const KEY_ROWS: usize = KEY_ACTIONS + 1;
const KEY_VIS_ROWS: usize = 14;

const ROW_Y: i16 = 44;
const ROW_H: i16 = 14;
const KEY_ROW_H: i16 = 11;

pub struct PcMenu {
    pub open: bool,
    pub page: usize,
    pub sel: [usize; 3],
    pub rebind: Option<usize>,
    pub mouse: Option<(f32, f32)>,
    pub mouse_prev: Option<(f32, f32)>,
    pub dirty: bool,
}

impl PcMenu {
    pub const fn new() -> Self {
        Self {
            open: false,
            page: PAGE_VIDEO,
            sel: [0, 0, 0],
            rebind: None,
            mouse: None,
            mouse_prev: None,
            dirty: false,
        }
    }

    pub fn open_menu(&mut self) {
        self.open = true;
        self.rebind = None;
        self.mouse_prev = self.mouse;
        self.dirty = true;
    }

    fn row_count(&self) -> usize {
        match self.page {
            PAGE_VIDEO => VIDEO_ROWS,
            PAGE_CONTROLS => CONTROL_ROWS,
            _ => KEY_ROWS,
        }
    }
}

pub struct MenuResult {
    pub changed: bool,
    pub close: bool,
    pub redraw: bool,
}

fn key_hit(mx: f32, my: f32, tabs: bool) -> Option<(usize, usize)> {
    if tabs {
        // Tab strip y 21..33.
        if my >= 21.0 && my < 34.0 {
            if mx >= 24.0 && mx < 84.0 {
                return Some((999, PAGE_VIDEO));
            }
            if mx >= 100.0 && mx < 186.0 {
                return Some((999, PAGE_CONTROLS));
            }
            if mx >= 202.0 && mx < 256.0 {
                return Some((999, PAGE_KEYS));
            }
        }
    }
    let _ = (mx, my);
    None
}

fn row_at(menu: &PcMenu, mx: f32, my: f32) -> Option<usize> {
    if mx < 18.0 || mx >= 302.0 {
        return None;
    }
    if my < ROW_Y as f32 - 2.0 {
        return None;
    }
    if menu.page == PAGE_KEYS {
        let start = key_scroll(menu);
        let j = ((my - ROW_Y as f32 + 2.0) / KEY_ROW_H as f32) as usize;
        if j >= KEY_VIS_ROWS {
            return None;
        }
        let row = start + j;
        if row < KEY_ROWS {
            // Keep clicks within the row's visual band.
            let y = ROW_Y as f32 + j as f32 * KEY_ROW_H as f32;
            if my >= y - 2.0 && my < y + KEY_ROW_H as f32 - 1.0 {
                return Some(row);
            }
        }
        None
    } else {
        let j = ((my - ROW_Y as f32 + 2.0) / ROW_H as f32) as usize;
        if j >= menu.row_count() {
            return None;
        }
        let y = ROW_Y as f32 + j as f32 * ROW_H as f32;
        if my >= y - 2.0 && my < y + ROW_H as f32 - 1.0 {
            Some(j)
        } else {
            None
        }
    }
}

fn key_scroll(menu: &PcMenu) -> usize {
    let sel = menu.sel[PAGE_KEYS];
    if sel >= KEY_VIS_ROWS {
        sel + 1 - KEY_VIS_ROWS
    } else {
        0
    }
}

fn wrap_add(v: i32, delta: i32, n: i32) -> i32 {
    let mut r = (v + delta) % n;
    if r < 0 {
        r += n;
    }
    r
}

fn cycle_opt(v: &mut Option<u8>, delta: i32) {
    let values = [0u8, 1, 2, 3, 4, 5, 6];
    let cur = v.unwrap_or(3);
    let idx = values.iter().position(|&x| x == cur).unwrap_or(3) as i32;
    let next = wrap_add(idx, delta, values.len() as i32) as usize;
    *v = Some(values[next]);
}

fn activate(menu: &mut PcMenu, cfg: &mut Config, dir: i32) -> MenuResult {
    let mut changed = false;
    let mut redraw = true;
    let page = menu.page;
    let sel = menu.sel[page];
    match page {
        PAGE_VIDEO => match sel {
            0 => {
                cfg.render_mode = match cfg.render_mode {
                    RenderMode::Pc => RenderMode::Ps1,
                    RenderMode::Ps1 => RenderMode::Pc,
                };
                if cfg.render_mode == RenderMode::Ps1 {
                    // The PS1 option starts as the faithful 320x240 affine
                    // console look; the rows below can re-enable enhanced
                    // software resolution/geometry/filter if wanted.
                    cfg.res_scale = 1;
                    cfg.geometry_correction = false;
                    cfg.texture_filter = false;
                }
                changed = true;
            }
            1 => {
                if cfg.render_mode == RenderMode::Ps1 {
                    let cur = cfg.res_scale.clamp(1, 4) as i32;
                    cfg.res_scale = wrap_add(cur - 1, dir, 4) as u8 + 1;
                    changed = true;
                } else {
                    redraw = false;
                }
            }
            2 => {
                cfg.texture_filter = !cfg.texture_filter;
                changed = true;
            }
            3 => {
                if cfg.render_mode == RenderMode::Ps1 {
                    cfg.geometry_correction = !cfg.geometry_correction;
                    changed = true;
                } else {
                    redraw = false;
                }
            }
            4 => {
                cfg.widescreen = !cfg.widescreen;
                changed = true;
            }
            5 => {
                cycle_opt(&mut cfg.scale, dir);
                changed = true;
            }
            6 => {
                cfg.fullscreen = !cfg.fullscreen;
                changed = true;
            }
            7 => {
                const RATES: [u16; 6] = [60, 90, 120, 144, 240, 0];
                let cur = cfg.fps_limit;
                let idx = RATES.iter().position(|&r| r == cur).unwrap_or(0) as i32;
                let next = wrap_add(idx, dir, RATES.len() as i32) as usize;
                cfg.fps_limit = RATES[next];
                changed = true;
            }
            _ => redraw = false,
        },
        PAGE_CONTROLS => match sel {
            0 => {
                let cur = (cfg.mouse_sensitivity * 100.0).round() as i32;
                let next = wrap_add(
                    ((cur - 10) / 10).clamp(0, 49),
                    dir,
                    50,
                ) as f64
                    * 10.0
                    + 10.0;
                cfg.mouse_sensitivity = (next.clamp(10.0, 500.0)) / 100.0;
                changed = true;
            }
            1 => {
                cfg.mouse_ui = !cfg.mouse_ui;
                changed = true;
            }
            2 => {
                cfg.mouse_look_direct = !cfg.mouse_look_direct;
                changed = true;
            }
            3 => {
                if dir == 0 {
                    cfg.bindings = DEFAULT_BINDINGS;
                    changed = true;
                } else {
                    redraw = false;
                }
            }
            _ => redraw = false,
        },
        _ => {
            if sel < KEY_ACTIONS {
                if dir == 0 {
                    menu.rebind = Some(sel);
                    redraw = true;
                } else {
                    redraw = false;
                }
            } else if dir == 0 {
                cfg.bindings = DEFAULT_BINDINGS;
                changed = true;
            } else {
                redraw = false;
            }
        }
    }
    MenuResult {
        changed,
        close: false,
        redraw,
    }
}

pub fn handle_input(
    menu: &mut PcMenu,
    cfg: &mut Config,
    keys: &[i32],
    left: bool,
    right: bool,
    wheel: i32,
) -> MenuResult {
    let mut changed = false;
    let mut close = false;
    let mut redraw = false;

    // Mouse hover/click (menu.mouse is already in logical 320x240 pixels).
    let mouse_moved = menu.mouse != menu.mouse_prev;
    menu.mouse_prev = menu.mouse;
    if let Some((mx, my)) = menu.mouse {
        if mouse_moved || left || right {
            if let Some((_, page)) = key_hit(mx, my, true) {
                if page != menu.page {
                    menu.page = page;
                    redraw = true;
                }
            }
            if let Some(row) = row_at(menu, mx, my) {
                if menu.sel[menu.page] != row {
                    menu.sel[menu.page] = row;
                    redraw = true;
                }
            }
        }
        if left {
            if let Some(row) = row_at(menu, mx, my) {
                if menu.rebind.is_none() {
                    menu.sel[menu.page] = row;
                    let res = activate(menu, cfg, 0);
                    changed |= res.changed;
                    redraw |= res.redraw;
                }
            }
        }
        if right {
            close = true;
        }
    }
    if wheel != 0 && menu.rebind.is_none() {
        let n = menu.row_count() as i32;
        let sel = &mut menu.sel[menu.page];
        *sel = wrap_add(*sel as i32, if wheel > 0 { -1 } else { 1 }, n) as usize;
        redraw = true;
    }

    if let Some(action) = menu.rebind {
        for &sc in keys {
            if sc == crate::sdl::SC_ESCAPE || sc == crate::sdl::SC_F2 {
                menu.rebind = None;
                redraw = true;
            } else {
                cfg.bindings[action] = sc;
                menu.rebind = None;
                changed = true;
                redraw = true;
            }
            break;
        }
        return MenuResult {
            changed,
            close,
            redraw,
        };
    }

    for &sc in keys {
        match sc {
            crate::sdl::SC_F2 | crate::sdl::SC_ESCAPE => {
                if menu.rebind.is_some() {
                    menu.rebind = None;
                } else {
                    close = true;
                }
                redraw = true;
            }
            crate::sdl::SC_TAB => {
                menu.page = (menu.page + 1) % PAGES;
                redraw = true;
            }
            crate::sdl::SC_UP => {
                let n = menu.row_count() as i32;
                let sel = &mut menu.sel[menu.page];
                *sel = wrap_add(*sel as i32, -1, n) as usize;
                redraw = true;
            }
            crate::sdl::SC_DOWN => {
                let n = menu.row_count() as i32;
                let sel = &mut menu.sel[menu.page];
                *sel = wrap_add(*sel as i32, 1, n) as usize;
                redraw = true;
            }
            crate::sdl::SC_LEFT => {
                let res = activate(menu, cfg, -1);
                changed |= res.changed;
                redraw |= res.redraw;
            }
            crate::sdl::SC_RIGHT => {
                let res = activate(menu, cfg, 1);
                changed |= res.changed;
                redraw |= res.redraw;
            }
            crate::sdl::SC_RETURN | crate::sdl::SC_SPACE => {
                let res = activate(menu, cfg, 0);
                changed |= res.changed;
                redraw |= res.redraw;
            }
            _ => {}
        }
    }
    if close {
        menu.rebind = None;
    }
    MenuResult {
        changed,
        close,
        redraw,
    }
}

// --- tiny 5x7 bitmap font ---------------------------------------------------

fn glyph(ch: char) -> [u8; 7] {
    let c = ch.to_ascii_uppercase();
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '/' => [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x06, 0x04, 0x08],
        ':' => [0x00, 0x06, 0x06, 0x00, 0x06, 0x06, 0x00],
        '%' => [0x19, 0x1A, 0x02, 0x04, 0x08, 0x0B, 0x13],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        _ => [0x00; 7],
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(
    argb: &mut [u32],
    w: usize,
    h: usize,
    sx: usize,
    sy: usize,
    ox: i16,
    oy: i16,
    x: i16,
    y: i16,
    rw: i16,
    rh: i16,
    color: u32,
) {
    // `ox`/`oy` are physical-pixel offsets of the centred 320x240 logical
    // layout inside the framebuffer.
    let sx_i = sx as i32;
    let sy_i = sy as i32;
    let x0 = (i32::from(x) * sx_i + i32::from(ox)).clamp(0, w as i32) as usize;
    let y0 = (i32::from(y) * sy_i + i32::from(oy)).clamp(0, h as i32) as usize;
    let x1 = ((i32::from(x) + i32::from(rw)) * sx_i + i32::from(ox)).clamp(0, w as i32) as usize;
    let y1 = ((i32::from(y) + i32::from(rh)) * sy_i + i32::from(oy)).clamp(0, h as i32) as usize;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for py in y0..y1 {
        let row = py * w;
        for px in x0..x1 {
            argb[row + px] = color;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    argb: &mut [u32],
    w: usize,
    h: usize,
    sx: usize,
    sy: usize,
    ox: i16,
    oy: i16,
    x: i16,
    y: i16,
    text: &str,
    color: u32,
    shadow: Option<u32>,
) {
    let mut cx = x;
    for ch in text.chars() {
        let g = glyph(ch);
        for (row, bits) in g.iter().enumerate() {
            for col in 0..5 {
                if bits & (0x10 >> col) != 0 {
                    let px0 = (cx + col as i16) as i32;
                    let py0 = (y + row as i16) as i32;
                    if let Some(sh) = shadow {
                        fill_rect(argb, w, h, sx, sy, ox, oy, px0 as i16 + 1, py0 as i16 + 1, 1, 1, sh);
                    }
                    if px0 >= 0 && py0 >= 0 {
                        fill_rect(argb, w, h, sx, sy, ox, oy, px0 as i16, py0 as i16, 1, 1, color);
                    }
                }
            }
        }
        cx += 6;
    }
}

fn text_width(s: &str) -> i16 {
    s.chars().count() as i16 * 6
}

#[allow(clippy::too_many_arguments)]
fn draw_text_centered(
    argb: &mut [u32],
    w: usize,
    h: usize,
    sx: usize,
    sy: usize,
    ox: i16,
    oy: i16,
    y: i16,
    text: &str,
    color: u32,
    shadow: Option<u32>,
) {
    let x = (320 - text_width(text)) / 2;
    draw_text(argb, w, h, sx, sy, ox, oy, x, y, text, color, shadow);
}

pub fn draw_overlay(argb: &mut [u32], w: usize, h: usize, cfg: &Config, menu: &PcMenu) {
    if argb.is_empty() || w == 0 || h == 0 {
        return;
    }
    let sy = (h / 240).max(1);
    let sx = sy;
    let ox = ((w as i32 - 320 * sx as i32) / 2).max(0) as i16;
    let oy = ((h as i32 - 240 * sy as i32) / 2).max(0) as i16;
    // Dim the frozen game frame.
    for px in argb.iter_mut() {
        let r = ((*px >> 16) & 0xff) / 3;
        let g = ((*px >> 8) & 0xff) / 3;
        let b = (*px & 0xff) / 3;
        *px = (r << 16) | (g << 8) | b;
    }
    const BG: u32 = 0x00101826;
    const BORDER: u32 = 0x00a8b8d0;
    const SEL_BG: u32 = 0x002b4f7a;
    const TEXT: u32 = 0x00f0f0f0;
    const LABEL: u32 = 0x00c8d4e0;
    const VALUE: u32 = 0x00ffe27a;
    const DIM: u32 = 0x008090a0;
    const SHADOW: u32 = 0x00060810;

    fill_rect(argb, w, h, sx, sy, ox, oy, 8, 4, 304, 232, BORDER);
    fill_rect(argb, w, h, sx, sy, ox, oy, 9, 5, 302, 230, BG);
    fill_rect(argb, w, h, sx, sy, ox, oy, 10, 6, 300, 1, 0x00405070);
    draw_text_centered(argb, w, h, sx, sy, ox, oy, 11, "PC SETTINGS", TEXT, Some(SHADOW));

    // Tabs.
    let tabs = ["VIDEO", "CONTROLS", "KEYS"];
    let tab_x = [24i16, 100, 202];
    let tab_w = [60i16, 86, 54];
    for i in 0..PAGES {
        let active = menu.page == i;
        if active {
            fill_rect(argb, w, h, sx, sy, ox, oy, tab_x[i], 21, tab_w[i], 13, 0x00355f8a);
        }
        let x = tab_x[i] + (tab_w[i] - text_width(tabs[i])) / 2;
        draw_text(
            argb,
            w,
            h,
            sx,
            sy,
            ox,
            oy,
            x,
            24,
            tabs[i],
            if active { TEXT } else { DIM },
            None,
        );
    }
    fill_rect(argb, w, h, sx, sy, ox, oy, 16, 36, 288, 1, 0x00405070);

    match menu.page {
        PAGE_VIDEO => {
            let rows = [
                (
                    "RENDERER",
                    match cfg.render_mode {
                        RenderMode::Pc => "PC GPU".to_string(),
                        RenderMode::Ps1 => "PS1".to_string(),
                    },
                ),
                (
                    "RESOLUTION",
                    match cfg.render_mode {
                        RenderMode::Pc => "WINDOW".to_string(),
                        RenderMode::Ps1 => match cfg.res_scale.clamp(1, 4) {
                            1 => "1X  320X240".to_string(),
                            2 => "2X  640X480".to_string(),
                            3 => "3X  960X720".to_string(),
                            _ => "4X 1280X960".to_string(),
                        },
                    },
                ),
                (
                    "TEXTURE FILTER",
                    if cfg.texture_filter { "ON" } else { "OFF" }.to_string(),
                ),
                (
                    "GEOMETRY CORRECTION",
                    match cfg.render_mode {
                        RenderMode::Pc => "BUILT-IN".to_string(),
                        RenderMode::Ps1 => {
                            if cfg.geometry_correction { "ON" } else { "OFF" }.to_string()
                        }
                    },
                ),
                (
                    "WIDESCREEN 16:9",
                    if cfg.widescreen { "ON" } else { "OFF" }.to_string(),
                ),
                (
                    "WINDOW SCALE",
                    match cfg.scale.unwrap_or(3) {
                        0 => "AUTO".to_string(),
                        n => format!("{}X", n),
                    },
                ),
                (
                    "FULLSCREEN",
                    if cfg.fullscreen { "ON" } else { "OFF" }.to_string(),
                ),
                (
                    "FRAME RATE",
                    match cfg.fps_limit {
                        0 => "UNLIMITED".to_string(),
                        60 => "60 (PS1)".to_string(),
                        n => format!("{}", n),
                    },
                ),
            ];
            for (i, (label, value)) in rows.iter().enumerate() {
                let y = ROW_Y + i as i16 * ROW_H;
                if menu.sel[PAGE_VIDEO] == i {
                    fill_rect(argb, w, h, sx, sy, ox, oy, 20, y - 2, 280, ROW_H - 2, SEL_BG);
                }
                draw_text(
                    argb,
                    w,
                    h,
                    sx,
                    sy,
                    ox,
                    oy,
                    26,
                    y,
                    label,
                    if menu.sel[PAGE_VIDEO] == i { TEXT } else { LABEL },
                    Some(SHADOW),
                );
                let vx = 296 - text_width(value);
                draw_text(argb, w, h, sx, sy, ox, oy, vx, y, value, VALUE, Some(SHADOW));
            }
        }
        PAGE_CONTROLS => {
            let sens = format!(
                "{}%",
                (cfg.mouse_sensitivity * 100.0).round().clamp(10.0, 500.0) as i32
            );
            let rows = [
                ("MOUSE SENSITIVITY", sens),
                (
                    "MOUSE UI CURSOR",
                    if cfg.mouse_ui { "ON" } else { "OFF" }.to_string(),
                ),
                (
                    "MOUSE FLICK LOOK",
                    if cfg.mouse_look_direct { "ON" } else { "OFF" }.to_string(),
                ),
                ("RESET KEY BINDINGS", "ENTER".to_string()),
            ];
            for (i, (label, value)) in rows.iter().enumerate() {
                let y = ROW_Y + i as i16 * ROW_H;
                if menu.sel[PAGE_CONTROLS] == i {
                    fill_rect(argb, w, h, sx, sy, ox, oy, 20, y - 2, 280, ROW_H - 2, SEL_BG);
                }
                draw_text(
                    argb,
                    w,
                    h,
                    sx,
                    sy,
                    ox,
                    oy,
                    26,
                    y,
                    label,
                    if menu.sel[PAGE_CONTROLS] == i { TEXT } else { LABEL },
                    Some(SHADOW),
                );
                let vx = 296 - text_width(value);
                draw_text(argb, w, h, sx, sy, ox, oy, vx, y, value, VALUE, Some(SHADOW));
            }
        }
        _ => {
            let start = key_scroll(menu);
            let sel = menu.sel[PAGE_KEYS];
            for j in 0..KEY_VIS_ROWS {
                let row = start + j;
                if row >= KEY_ROWS {
                    break;
                }
                let y = ROW_Y + j as i16 * KEY_ROW_H;
                if sel == row {
                    fill_rect(argb, w, h, sx, sy, ox, oy, 20, y - 2, 280, KEY_ROW_H - 1, SEL_BG);
                }
                let label = if row < KEY_ACTIONS {
                    KEY_ACTION_NAMES[row]
                } else {
                    "RESET KEY BINDINGS"
                };
                draw_text(
                    argb,
                    w,
                    h,
                    sx,
                    sy,
                    ox,
                    oy,
                    26,
                    y,
                    label,
                    if sel == row { TEXT } else { LABEL },
                    Some(SHADOW),
                );
                let value = if row == KEY_ACTIONS {
                    "ENTER".to_string()
                } else if menu.rebind == Some(row) {
                    "PRESS KEY...".to_string()
                } else {
                    let mut n = crate::sdl::Sdl::key_name(cfg.bindings[row]);
                    if n.len() > 14 {
                        n.truncate(14);
                    }
                    n
                };
                let vx = 296 - text_width(&value);
                draw_text(argb, w, h, sx, sy, ox, oy, vx, y, &value, VALUE, Some(SHADOW));
            }
        }
    }

    fill_rect(argb, w, h, sx, sy, ox, oy, 16, 208, 288, 1, 0x00405070);
    if menu.rebind.is_some() {
        draw_text_centered(
            argb,
            w,
            h,
            sx,
            sy,
            ox,
            oy,
            214,
            "PRESS A KEY FOR THIS ACTION",
            VALUE,
            Some(SHADOW),
        );
        draw_text_centered(
            argb,
            w,
            h,
            sx,
            sy,
            ox,
            oy,
            226,
            "ESC CANCELS  F2 CLOSES",
            DIM,
            None,
        );
    } else {
        draw_text_centered(
            argb,
            w,
            h,
            sx,
            sy,
            ox,
            oy,
            214,
            "UP/DOWN SELECT  LEFT/RIGHT CHANGE  ENTER OK",
            DIM,
            None,
        );
        draw_text_centered(
            argb,
            w,
            h,
            sx,
            sy,
            ox,
            oy,
            226,
            "TAB PAGE  MOUSE CLICK  F2/ESC CLOSE",
            DIM,
            None,
        );
    }
    if let Some((mx, my)) = menu.mouse {
        let px = ox as f32 + mx * sx as f32;
        let py = oy as f32 + my * sy as f32;
        crate::draw_ui_cursor_px(argb, w, h, px, py, sx.min(sy) as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_changes_video_controls_and_bindings() {
        let mut cfg = Config::default();
        cfg.res_scale = 2;
        cfg.fps_limit = 60;
        let mut menu = PcMenu::new();
        menu.open_menu();
        // Renderer row (0): right switches PC -> PS1.
        let r = handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_RIGHT], false, false, 0);
        assert!(r.changed);
        assert_eq!(cfg.render_mode, RenderMode::Ps1);
        // Switching to PS1 resets to the faithful 320x240 affine look;
        // resolution row (1) can then cycle 1x -> 2x.
        assert_eq!(cfg.res_scale, 1);
        assert!(!cfg.geometry_correction);
        menu.sel[PAGE_VIDEO] = 1;
        let r = handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_RIGHT], false, false, 0);
        assert!(r.changed);
        assert_eq!(cfg.res_scale, 2);
        // Widescreen row toggles true 16:9 on/off.
        menu.sel[PAGE_VIDEO] = 4;
        let r = handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_RIGHT], false, false, 0);
        assert!(r.changed);
        assert!(cfg.widescreen);
        handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_LEFT], false, false, 0);
        assert!(!cfg.widescreen);
        // Jump to FRAME RATE row and cycle 60 -> 90.
        menu.sel[PAGE_VIDEO] = 7;
        let r = handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_RIGHT], false, false, 0);
        assert!(r.changed);
        assert_eq!(cfg.fps_limit, 90);
        // Controls page: mouse sensitivity +10%.
        menu.page = PAGE_CONTROLS;
        menu.sel[PAGE_CONTROLS] = 0;
        let before = cfg.mouse_sensitivity;
        handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_RIGHT], false, false, 0);
        assert!(cfg.mouse_sensitivity > before);
        // Keys page: enter rebind, next key becomes binding.
        menu.page = PAGE_KEYS;
        menu.sel[PAGE_KEYS] = 0;
        handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_RETURN], false, false, 0);
        assert_eq!(menu.rebind, Some(0));
        handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_P], false, false, 0);
        assert_eq!(cfg.bindings[0], crate::sdl::SC_P);
        assert_eq!(menu.rebind, None);
        // Escape/F2 closes.
        let r = handle_input(&mut menu, &mut cfg, &[crate::sdl::SC_F2], false, false, 0);
        assert!(r.close);
        // Overlay paints the buffer.
        let mut buf = vec![0u32; 320 * 240];
        menu.page = PAGE_VIDEO;
        draw_overlay(&mut buf, 320, 240, &cfg, &menu);
        assert!(buf.iter().any(|&p| p != 0));
        // Wide frame: the 320x240 logical menu is centred, not stretched.
        let mut wide = vec![0u32; 852 * 480];
        draw_overlay(&mut wide, 852, 480, &cfg, &menu);
        // Panel interior at physical (400, 240) is drawn; the side margin
        // (physical x=20) stays dimmed background, not menu panel.
        assert_ne!(wide[240 * 852 + 400], 0);
        assert_eq!(wide[240 * 852 + 20], 0);
    }

    #[test]
    fn overlay_offsets_are_physical_pixels_not_scaled_again() {
        let mut buf = vec![0u32; 1920 * 1080];
        let cfg = Config::default();
        let mut menu = PcMenu::new();
        menu.open_menu();
        // The panel border starts at physical ox + 8*sx = 320+32.
        fill_rect(&mut buf, 1920, 1080, 4, 4, 320, 60, 8, 4, 304, 232, 0x00ff_ffff);
        assert_eq!(buf[(60 + 4 * 4 + 5) * 1920 + (320 + 8 * 4 + 5)], 0x00ff_ffff);
        // Old double-offset code would paint far past the centred panel's
        // right edge (x=1568 here); this pixel stays untouched.
        assert_eq!(buf[(60 + 4 * 4 + 5) * 1920 + 1700], 0);
        let _ = (cfg, menu);
    }

    #[test]
    fn menu_preview_writes_when_requested() {
        let Ok(path) = std::env::var("VOXIDE_MENU_PREVIEW_PATH") else {
            return;
        };
        let cfg = Config::default();
        let mut menu = PcMenu::new();
        menu.open_menu();
        menu.mouse = Some((250.0, 60.0));
        let (w, h) = (640usize, 480usize);
        let mut buf = vec![0u32; w * h];
        for y in 0..h {
            for x in 0..w {
                let c = if ((x / 32) + (y / 32)) % 2 == 0 { 0x00306030 } else { 0x00508040 };
                buf[y * w + x] = c;
            }
        }
        draw_overlay(&mut buf, w, h, &cfg, &menu);
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for p in &buf {
            out.push(((*p >> 16) & 255) as u8);
            out.push(((*p >> 8) & 255) as u8);
            out.push((*p & 255) as u8);
        }
        std::fs::write(path, out).unwrap();
    }
}
