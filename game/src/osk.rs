//! Safe-area-aware PS4-style on-screen keyboard for text fields.
//!
//! Adapted from the SDK's `psx-osk` crate (GPL-2.0-or-later) so the panel,
//! keys and labels scale with the UI SAFE AREA setting just like the rest of
//! the menus. Keys are 10-unit columns across a 300px row on a 320x240 design
//! space; `rect_now`/`text_now` transform them around the screen centre.

use psx_font::FontAtlas;

use crate::{button, ButtonState};

/// What pressing the highlighted key does. Toggles (Shift/Sym) return `None`.
pub enum Action {
    None,
    Insert(u8),
    Backspace,
    Commit,
}

/// D-pad direction for [`Keyboard::step`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

// Palette::GRAY from psx-osk.
const PANEL: (u8, u8, u8) = (24, 24, 28);
const KEY: (u8, u8, u8) = (52, 52, 60);
const HOT: (u8, u8, u8) = (90, 70, 30);
const ACCENT: (u8, u8, u8) = (200, 200, 210);
const ACCENT_TEXT: (u8, u8, u8) = (16, 16, 20);
const TEXT: (u8, u8, u8) = (220, 220, 225);
const DIM: (u8, u8, u8) = (140, 140, 150);

#[derive(Copy, Clone)]
enum Key {
    Ch(u8),
    Shift,
    Sym,
    Space,
    Del,
    Ok,
}

const LETTERS: [&[u8; 10]; 4] = [b"1234567890", b"QWERTYUIOP", b"ASDFGHJKL'", b"ZXCVBNM.,:"];
const SYMBOLS: [&[u8; 10]; 4] = [b"1234567890", b"+-*/=()%^$", b".,:;!?@#&|", b"<>[]{}\"'\\`"];

const FROW: [(Key, i16, i16); 5] = [
    (Key::Shift, 0, 2),
    (Key::Sym, 2, 2),
    (Key::Space, 4, 3),
    (Key::Del, 7, 1),
    (Key::Ok, 8, 2),
];

const ROWS: usize = 5;
const X0: i16 = 8;
const UW: i16 = 30;
const KH: i16 = 18;
const HINT_BAND: i16 = 22;
const BOTTOM_MARGIN: i16 = 14;
const PANEL_HEIGHT: i16 = HINT_BAND + ROWS as i16 * KH + BOTTOM_MARGIN;
const PANEL_TOP: i16 = 240 - PANEL_HEIGHT;
const KEYS_TOP: i16 = PANEL_TOP + HINT_BAND;

/// The keyboard state machine: highlight position + page/case toggles.
pub struct Keyboard {
    row: usize,
    col: usize,
    shift: bool,
    sym: bool,
}

impl Keyboard {
    pub const fn new() -> Self {
        Keyboard {
            row: 1,
            col: 0,
            shift: false,
            sym: false,
        }
    }

    #[optimize(size)]
    fn row_len(&self, r: usize) -> usize {
        if r == 4 {
            FROW.len()
        } else {
            10
        }
    }

    #[optimize(size)]
    fn span(&self, r: usize, c: usize) -> (i16, i16) {
        if r == 4 {
            let (_, s, w) = FROW[c];
            (s, w)
        } else {
            (c as i16, 1)
        }
    }

    #[optimize(size)]
    fn centre2(&self, r: usize, c: usize) -> i16 {
        let (s, w) = self.span(r, c);
        2 * s + w
    }

    #[optimize(size)]
    fn key_at(&self, r: usize, c: usize) -> Key {
        if r == 4 {
            FROW[c].0
        } else {
            let page = if self.sym { &SYMBOLS } else { &LETTERS };
            Key::Ch(page[r][c])
        }
    }

    #[optimize(size)]
    fn cased(&self, c: u8) -> u8 {
        if !self.shift && c.is_ascii_uppercase() {
            c + 32
        } else {
            c
        }
    }

    /// Step the highlight one cell, wrapping across every edge.
    #[inline(never)]
    #[optimize(size)]
    pub fn step(&mut self, dir: Direction) {
        let n = self.row_len(self.row);
        match dir {
            Direction::Left => self.col = (self.col + n - 1) % n,
            Direction::Right => self.col = (self.col + 1) % n,
            Direction::Up | Direction::Down => {
                let nr = if dir == Direction::Up {
                    (self.row + ROWS - 1) % ROWS
                } else {
                    (self.row + 1) % ROWS
                };
                let want = self.centre2(self.row, self.col);
                self.row = nr;
                let mut best = 0;
                let mut best_d = i16::MAX;
                let mut c = 0;
                while c < self.row_len(nr) {
                    let d = (self.centre2(nr, c) - want).abs();
                    if d < best_d {
                        best_d = d;
                        best = c;
                    }
                    c += 1;
                }
                self.col = best;
            }
        }
    }

    /// Activate the highlighted key.
    #[optimize(size)]
    pub fn activate(&mut self) -> Action {
        match self.key_at(self.row, self.col) {
            Key::Ch(c) => Action::Insert(self.cased(c)),
            Key::Space => Action::Insert(b' '),
            Key::Del => Action::Backspace,
            Key::Ok => Action::Commit,
            Key::Shift => {
                self.shift = !self.shift;
                Action::None
            }
            Key::Sym => {
                self.sym = !self.sym;
                Action::None
            }
        }
    }

    /// Controller shortcuts for the on-screen keyboard: L3 toggles shift, R3
    /// switches the symbol page, Square backspaces, Triangle inserts a space
    /// and Start commits. Returns None when no shortcut was pressed.
    #[optimize(size)]
    pub fn shortcut(&mut self, pad: ButtonState, prev: ButtonState) -> Option<Action> {
        if pad.pressed_since(prev, button::L3) {
            self.shift = !self.shift;
            return Some(Action::None);
        }
        if pad.pressed_since(prev, button::R3) {
            self.sym = !self.sym;
            return Some(Action::None);
        }
        if pad.pressed_since(prev, button::SQUARE) {
            return Some(Action::Backspace);
        }
        if pad.pressed_since(prev, button::TRIANGLE) {
            return Some(Action::Insert(b' '));
        }
        if pad.pressed_since(prev, button::START) {
            return Some(Action::Commit);
        }
        None
    }

    /// Draw the panel, keys, and `hint` line, scaled for UI safe area.
    #[inline(never)]
    #[optimize(size)]
    pub fn draw(&self, font: &FontAtlas, hint: &str) {
        crate::rect_now(0, PANEL_TOP, 320, PANEL_HEIGHT, PANEL.0, PANEL.1, PANEL.2);
        crate::text_now(font, 6, PANEL_TOP + 2, hint, DIM);
        crate::text_now(
            font,
            6,
            PANEL_TOP + 11,
            "L3:SHIFT R3:SYM /\\:SPACE START:OK",
            DIM,
        );
        let mut r = 0usize;
        while r < ROWS {
            let cols = self.row_len(r);
            let mut c = 0usize;
            while c < cols {
                let (s, w) = self.span(r, c);
                let x = X0 + s * UW;
                let y = KEYS_TOP + r as i16 * KH;
                let kw = w * UW;
                let sel = r == self.row && c == self.col;
                let key = self.key_at(r, c);
                let active = matches!((key, self.shift), (Key::Shift, true))
                    || matches!((key, self.sym), (Key::Sym, true));
                let bg = if sel {
                    ACCENT
                } else if active {
                    HOT
                } else {
                    KEY
                };
                crate::rect_now(x + 1, y + 1, kw - 2, KH - 2, bg.0, bg.1, bg.2);
                let mut buf = [0u8; 6];
                let label: &[u8] = match key {
                    Key::Ch(ch) => {
                        buf[0] = self.cased(ch);
                        &buf[..1]
                    }
                    Key::Shift => b"SH",
                    Key::Sym => {
                        if self.sym {
                            b"ABC"
                        } else {
                            b"@#"
                        }
                    }
                    Key::Space => b"SPACE",
                    Key::Del => b"DEL",
                    Key::Ok => b"OK",
                };
                let tint = if sel { ACCENT_TEXT } else { TEXT };
                let tw = label.len() as i16 * 8;
                let text = unsafe { core::str::from_utf8_unchecked(label) };
                crate::text_now(font, x + kw / 2 - tw / 2, y + (KH - 8) / 2, text, tint);
                c += 1;
            }
            r += 1;
        }
    }
}

impl Default for Keyboard {
    #[optimize(size)]
    fn default() -> Self {
        Self::new()
    }
}
