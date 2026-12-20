//! The new world screen: how large the world is to be, beside what the memory
//! card in slot 1 holds and how much of it that size could come to use.

use crate::*;

/// Blocks a choice can come to need. Saves replace their files in place, so
/// the peak is just the stored world itself.
fn need(regions: u8) -> usize {
    match regions {
        // A 3-block main save.
        0 | 1 => 3,
        // 2 blocks a region, 1 each for the Inferno, the Void and the main
        // save.
        n => 2 * n as usize + 3,
    }
}

const CHOICES: [(u8, &str, &str, &str); 5] = [
    (0, "ENDLESS", "NO EDGES.", "4096 CHANGES IN ALL."),
    (1, "1 REGION", "128 X 128, WALLED.", "4096 CHANGES IN ALL."),
    (2, "2 REGIONS", "LOOPS EAST TO WEST.", "4096 EACH; INFERNO/VOID 2000."),
    (3, "3 REGIONS", "LOOPS EAST TO WEST.", "4096 EACH; INFERNO/VOID 2000."),
    (4, "4 REGIONS", "2 X 2, LOOPS BOTH WAYS.", "4096 EACH; INFERNO/VOID 2000."),
];

/// Frames between looks at the card, so that a swapped card shows.
const RESCAN: u32 = 60;

/// Blocks a new world may use: what is free, and the old world's. One is kept
/// for the settings if they are not there yet.
fn room(s: &save::Space) -> usize {
    if !s.card {
        return 0;
    }
    psx_mc::DATA_BLOCKS.saturating_sub(s.other + s.settings.max(1))
}

/// Endless and one region can be begun without the room, unsaved until there is
/// some; larger worlds cannot.
fn allowed(regions: u8, s: &save::Space) -> bool {
    regions <= 1 || need(regions) <= room(s)
}

fn text(font: &FontAtlas, y: i16, line: &str, color: (u8, u8, u8)) {
    let x = (SCREEN_W as i16 - line.len() as i16 * 8) / 2;
    font.draw_text(x, y, line, color);
}

/// The card as its 15 blocks, two rows.
fn draw_card(s: &save::Space, wanted: usize) {
    let free = psx_mc::DATA_BLOCKS.saturating_sub(s.other + s.settings);
    for i in 0..psx_mc::DATA_BLOCKS {
        let (x, y) = (64 + (i % 8) as i16 * 24, 96 + (i / 8) as i16 * 24);
        let after = i.wrapping_sub(s.other + s.settings);
        let c = if !s.card {
            (0x30, 0x30, 0x30)
        } else if i < s.other {
            (0x90, 0x90, 0x90)
        } else if i < s.other + s.settings {
            (0x40, 0x70, 0xE0)
        } else if after < wanted.min(free) {
            (0x50, 0xC0, 0x40)
        } else if after < s.world {
            (0xD0, 0x80, 0x30)
        } else {
            (0x40, 0x40, 0x48)
        };
        gpu::draw_rect_flat(x, y, 20, 20, 0, 0, 0);
        gpu::draw_rect_flat(x + 2, y + 2, 16, 16, c.0, c.1, c.2);
    }
}

/// Run the screen until a size is chosen (its region count) or Circle backs out.
/// With a world already on the card, Cross then asks before erasing it; only
/// the confirming Cross deletes the old world and returns the choice.
#[inline(never)]
#[optimize(size)]
pub fn run(fb: &mut screen::Screen, font: &FontAtlas) -> Option<u8> {
    let mut sel = 0usize;
    let mut space = save::space(SETTINGS_FILE);
    let mut prev = poll_pad().buttons;
    let mut confirm = false;
    let mut erase_failed = false;
    let mut t = 0u32;
    loop {
        sfx::tick();
        music::tick();
        let pad = poll_pad().buttons;
        let (regions, name, shape, about) = CHOICES[sel];
        if confirm {
            if pad.pressed_since(prev, button::CIRCLE) {
                confirm = false;
                erase_failed = false;
                sfx::blip();
            } else if pad.pressed_since(prev, button::CROSS) {
                if save::erase_world() {
                    sfx::confirm();
                    return Some(regions);
                }
                erase_failed = true;
                sfx::blip();
            }
        } else {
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
                if allowed(regions, &space) {
                    if space.world != 0 {
                        confirm = true;
                        erase_failed = false;
                        sfx::blip();
                    } else {
                        sfx::confirm();
                        return Some(regions);
                    }
                } else {
                    sfx::blip();
                }
            }
        }
        prev = pad;
        t = t.wrapping_add(1);
        if t % RESCAN == 0 {
            space = save::space(SETTINGS_FILE);
        }

        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, 320, 240, 0x18, 0x14, 0x10);
        if confirm {
            text(font, 48, "ERASE THE SAVED WORLD?", white);
            text(font, 80, "Creating a new world will", grey);
            text(font, 92, "erase the world on this card.", grey);
            text(font, 112, "THIS CANNOT BE UNDONE.", amber);
            if erase_failed {
                text(font, 136, "COULD NOT ERASE THE WORLD.", amber);
                text(font, 148, "CHECK THE MEMORY CARD.", amber);
            }
            text(font, 190, "X: ERASE AND CREATE", white);
            text(font, 202, "O: BACK", white);
        } else {
            let wanted = need(regions);
            let fits = wanted <= room(&space);
            text(font, 12, "NEW WORLD", white);
            text(font, 36, "<             >", grey);
            text(font, 36, name, if allowed(regions, &space) { white } else { grey });
            text(font, 52, shape, grey);
            text(font, 64, about, grey);
            let mut line = *b"NEEDS UP TO 00 OF 15 BLOCKS";
            line[12] = b'0' + (wanted / 10) as u8;
            line[13] = b'0' + (wanted % 10) as u8;
            if let Ok(line) = core::str::from_utf8(&line) {
                text(font, 80, line, white);
            }
            draw_card(&space, wanted);
            text(font, 148, "GREEN: THIS WORLD   GREY: OTHER", grey);
            text(font, 160, "BLUE: SETTINGS  ORANGE: OLD WORLD", grey);
            if !space.card {
                text(font, 178, "NO MEMORY CARD IN SLOT 1.", amber);
            } else if !fits {
                text(font, 178, "NOT ENOUGH FREE BLOCKS.", amber);
            } else if space.world != 0 {
                text(font, 178, "ERASES THE WORLD ON THIS CARD.", amber);
            }
            if !fits {
                if regions <= 1 {
                    text(font, 190, "YOU CAN PLAY, BUT NOT SAVE UNTIL", amber);
                    text(font, 202, "THERE IS ROOM.", amber);
                } else {
                    text(font, 190, "CHOOSE A SMALLER WORLD.", amber);
                }
            }
            text(font, 224, "X: CREATE     O: BACK", white);
        }
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}
