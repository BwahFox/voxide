//! Legacy screen from the abandoned finite-region experiment: Endless
//! (default) or one walled 128x128 region beside what the memory card holds.
//! The region direction was dropped in favour of the endless streaming world
//! and OPTIONS > GAMEPLAY > RESET CHUNK...; this screen is no longer opened.

use crate::*;

/// Endless is the default new world. One region is the walled 128x128 option.
pub const DEFAULT_REGIONS: u8 = 0;
/// Both choices keep their edits in the same 3-block main save.
const NEED: usize = 3;

const CHOICES: [(u8, &str, &str, &str); 2] = [
    (0, "ENDLESS", "NO EDGES.", "4096 CHANGES IN ALL."),
    (1, "128 X 128", "WALLED.", "4096 CHANGES IN ALL."),
];

/// Frames between looks at the card, so that a swapped card shows.
const RESCAN: u32 = 60;

/// Blocks a new world may use: what is free, and the old world's. One is kept
/// for the settings if they are not there yet.
fn room(s: &save::Space) -> usize {
    if !s.card {
        return 0;
    }
    psx_mc::DATA_BLOCKS.saturating_sub(s.other + s.demos + s.settings.max(1))
}

fn text(font: &FontAtlas, y: i16, line: &str, color: (u8, u8, u8)) {
    let x = (SCREEN_W as i16 - line.len() as i16 * 8) / 2;
    crate::text_now(font, x, y, line, color);
}

/// The card as its 15 blocks, two rows.
fn draw_card(s: &save::Space, wanted: usize) {
    let free = psx_mc::DATA_BLOCKS.saturating_sub(s.other + s.demos + s.settings);
    for i in 0..psx_mc::DATA_BLOCKS {
        let (x, y) = (64 + (i % 8) as i16 * 24, 96 + (i / 8) as i16 * 24);
        let after = i.wrapping_sub(s.other + s.demos + s.settings);
        let c = if !s.card {
            (0x30, 0x30, 0x30)
        } else if i < s.other + s.demos {
            (0x90, 0x90, 0x90)
        } else if i < s.other + s.demos + s.settings {
            (0x40, 0x70, 0xE0)
        } else if after < wanted.min(free) {
            (0x50, 0xC0, 0x40)
        } else if after < s.world {
            (0xD0, 0x80, 0x30)
        } else {
            (0x40, 0x40, 0x48)
        };
        crate::rect_now(x, y, 20, 20, 0, 0, 0);
        crate::rect_now(x + 2, y + 2, 16, 16, c.0, c.1, c.2);
    }
}

/// Run the screen until the player creates a world or backs out. Other saved
/// worlds stay on the card; this world takes the first free slot when saved.
#[inline(never)]
#[optimize(size)]
pub fn run(fb: &mut screen::Screen, font: &FontAtlas) -> Option<u8> {
    let mut sel = 0usize;
    let mut space = save::space(SETTINGS_FILE);
    let mut prev = poll_pad().buttons;
    let mut t = 0u32;
    loop {
        sfx::tick();
        music::tick();
        let pad = poll_pad().buttons;
        let (regions, name, shape, about) = CHOICES[sel];
        if pad.pressed_since(prev, button::CIRCLE) {
            sfx::blip();
            return None;
        }
        if pad.pressed_since(prev, button::LEFT) {
            sel = (sel + CHOICES.len() - 1) % CHOICES.len();
            sfx::blip();
        }
        if pad.pressed_since(prev, button::RIGHT) {
            sel = (sel + 1) % CHOICES.len();
            sfx::blip();
        }
        if pad.pressed_since(prev, button::CROSS) {
            space = save::space(SETTINGS_FILE);
            sfx::confirm();
            return Some(regions);
        }
        prev = pad;
        t = t.wrapping_add(1);
        if t % RESCAN == 0 {
            space = save::space(SETTINGS_FILE);
        }

        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        let fits = NEED <= room(&space);
        gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 0x18, 0x14, 0x10);
        text(font, 12, "NEW WORLD", white);
        text(font, 36, "<             >", grey);
        text(font, 36, name, white);
        text(font, 52, shape, grey);
        text(font, 64, about, grey);
        text(font, 80, "NEEDS UP TO 03 OF 15 BLOCKS", white);
        draw_card(&space, NEED);
        text(font, 148, "GREEN: THIS WORLD   GREY: OTHER", grey);
        text(font, 160, "BLUE: SETTINGS  ORANGE: OLD WORLD", grey);
        if !space.card {
            text(font, 178, "NO MEMORY CARD IN SLOT 1.", amber);
        } else if !fits {
            text(font, 178, "NOT ENOUGH FREE BLOCKS.", amber);
            text(font, 190, "YOU CAN PLAY, BUT NOT SAVE UNTIL", amber);
            text(font, 202, "THERE IS ROOM.", amber);
        } else if space.world != 0 {
            text(font, 178, "OTHER WORLDS STAY ON THE CARD.", grey);
        }
        text(font, 224, "X: CREATE     O: BACK", white);
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}
