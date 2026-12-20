//! The LOAD WORLD picker: every saved world the card holds, with load and
//! delete. Saves are independent slots named VOXIDE01..99.

use crate::*;

fn text(font: &FontAtlas, y: i16, line: &str, color: (u8, u8, u8)) {
    let x = (SCREEN_W as i16 - line.len() as i16 * 8) / 2;
    font.draw_text(x, y, line, color);
}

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

fn make_buf(prefix: &[u8], num: usize, suffix: &[u8], out: &mut [u8; 32]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < prefix.len() {
        out[n] = prefix[i];
        n += 1;
        i += 1;
    }
    put_dec(out, &mut n, num);
    i = 0;
    while i < suffix.len() {
        out[n] = suffix[i];
        n += 1;
        i += 1;
    }
    n
}

/// Pick a saved world to load, or None to back out. Square deletes the
/// selected world after a confirmation.
#[inline(never)]
#[optimize(size)]
pub fn pick(font: &FontAtlas, fb: &mut screen::Screen) -> Option<u8> {
    crate::settle_gpu();
    let mut sel = 0usize;
    let mut confirm = false;
    let mut failed = false;
    let mut prev = poll_pad().buttons;
    loop {
        let list = save::worlds();
        if list.count == 0 {
            return None;
        }
        if sel >= list.count {
            sel = list.count - 1;
        }
        sfx::tick();
        music::tick();
        let pad = poll_pad().buttons;
        if confirm {
            if pad.pressed_since(prev, button::CIRCLE) {
                confirm = false;
                failed = false;
                sfx::blip();
            } else if pad.pressed_since(prev, button::CROSS) {
                if save::delete_world(list.entries[sel].slot) {
                    confirm = false;
                    failed = false;
                    sfx::blip();
                } else {
                    failed = true;
                    sfx::blip();
                }
            }
        } else if pad.pressed_since(prev, button::CIRCLE) {
            sfx::blip();
            return None;
        } else if pad.pressed_since(prev, button::UP) {
            sel = if sel == 0 { list.count - 1 } else { sel - 1 };
            sfx::blip();
        } else if pad.pressed_since(prev, button::DOWN) {
            sel = (sel + 1) % list.count;
            sfx::blip();
        } else if pad.pressed_since(prev, button::CROSS) {
            return Some(list.entries[sel].slot);
        } else if pad.pressed_since(prev, button::SQUARE) {
            confirm = true;
            failed = false;
            sfx::blip();
        }
        prev = pad;

        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, 320, 240, 0x18, 0x14, 0x10);
        if confirm {
            let mut line = [0u8; 32];
            let n = make_buf(b"DELETE WORLD ", list.entries[sel].slot as usize + 1, b"?", &mut line);
            let title = unsafe { core::str::from_utf8_unchecked(&line[..n]) };
            text(font, 48, title, white);
            text(font, 80, "THIS CANNOT BE UNDONE.", amber);
            if failed {
                text(font, 104, "COULD NOT DELETE.", amber);
            }
            text(font, 190, "X: DELETE", white);
            text(font, 202, "O: BACK", white);
        } else {
            text(font, 12, "LOAD WORLD", white);
            let mut slot = 0;
            while slot < list.count {
                let y = 32 + slot as i16 * 12;
                if slot == sel {
                    gpu::draw_rect_flat(34, y - 2, 252, 11, 0x40, 0x70, 0xE0);
                }
                let mut line = [0u8; 32];
                let n = make_buf(b"WORLD ", list.entries[slot].slot as usize + 1, b"", &mut line);
                let left = unsafe { core::str::from_utf8_unchecked(&line[..n]) };
                let color = if slot == sel { white } else { grey };
                font.draw_text(42, y, left, color);
                let mut right = [0u8; 16];
                let mut rn = 0;
                put_dec(&mut right, &mut rn, list.entries[slot].blocks as usize);
                let blk = b" BLOCKS";
                let mut k = 0;
                while k < blk.len() {
                    right[rn] = blk[k];
                    rn += 1;
                    k += 1;
                }
                let right = unsafe { core::str::from_utf8_unchecked(&right[..rn]) };
                font.draw_text(278 - rn as i16 * 8, y, right, color);
                slot += 1;
            }
            text(font, 224, "X: LOAD  SQUARE: DELETE  O: BACK", white);
        }
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}
