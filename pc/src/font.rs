//! 8x8 bitmap font using the same PS1 BASIC font atlas (game's psx-font crate
//! `fonts::basic::BASIC_BITMAP`) so menus and HUD match the console's text.

mod basic_font {
    include!(concat!(env!("OUT_DIR"), "/basic_font.rs"));
}

pub const GLYPH_W: i32 = 8;
pub const GLYPH_H: i32 = 8;

#[inline]
fn glyph_bit(ch: u8, row: usize, col: usize) -> bool {
    let i = ((ch as usize).min(127)) * 8 + row;
    let byte = basic_font::BASIC_BITMAP[i];
    // LSB = leftmost pixel in this font.
    (byte >> col) & 1 != 0
}

pub fn text_width(text: &str, scale: i32) -> i32 {
    text.chars().count() as i32 * GLYPH_W * scale
}

pub fn draw_text(
    fb: &mut [u32],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    text: &str,
    color: (u8, u8, u8),
    scale: i32,
) {
    let scale = scale.max(1);
    let rgb = 0xFF00_0000 | ((color.0 as u32) << 16) | ((color.1 as u32) << 8) | (color.2 as u32);
    let mut cx = x;
    for ch in text.chars() {
        let c = ch as u32;
        let b = if c < 128 { c as u8 } else { b'?' };
        if b != b' ' {
            for row in 0..8 {
                for col in 0..8 {
                    if glyph_bit(b, row, col) {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = cx + col as i32 * scale + sx;
                                let py = y + row as i32 * scale + sy;
                                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                                    fb[py as usize * w + px as usize] = rgb;
                                }
                            }
                        }
                    }
                }
            }
        }
        cx += GLYPH_W * scale;
    }
}

pub fn draw_text_shadow(
    fb: &mut [u32],
    w: usize,
    h: usize,
    x: i32,
    y: i32,
    text: &str,
    color: (u8, u8, u8),
    scale: i32,
) {
    draw_text(fb, w, h, x + scale, y + scale, text, (24, 24, 28), scale);
    draw_text(fb, w, h, x, y, text, color, scale);
}
