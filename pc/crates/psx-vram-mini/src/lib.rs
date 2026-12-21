//! Minimal host-side stand-in for PSoXide's `psx-vram` crate.
//!
//! The PC port only calls the pure texture-generation helpers in the shared
//! `game/src/tex.rs`. Those functions construct VRAM handles and call
//! `upload_bytes`, but the PC renderer reads the generated tile indices via
//! `host_tile_texel` instead of uploading them to a PS1 GPU, so uploads here
//! are no-ops and the types preserve only the coordinate/UV rules.

#![no_std]

pub const VRAM_WIDTH: u16 = 1024;
pub const VRAM_HEIGHT: u16 = 512;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Color555(u16);

impl Color555 {
    pub const fn rgb8(r: u8, g: u8, b: u8) -> Self {
        let r = (r as u16) >> 3;
        let g = (g as u16) >> 3;
        let b = (b as u16) >> 3;
        Self(r | (g << 5) | (b << 10))
    }
    pub const fn with_mask_bit(self) -> Self {
        Self(self.0 | 0x8000)
    }
    pub const fn as_u16(self) -> u16 {
        self.0
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VramRect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

impl VramRect {
    pub const fn new(x: u16, y: u16, w: u16, h: u16) -> Self {
        Self { x, y, w, h }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TextureDepth {
    Bit4 = 0,
    Bit8 = 1,
    Bit15 = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TexturePage {
    x: u16,
    y: u16,
    depth: TextureDepth,
}

impl TexturePage {
    pub const fn new(x: u16, y: u16, depth: TextureDepth) -> Self {
        Self { x, y, depth }
    }
    pub const fn x(self) -> u16 {
        self.x
    }
    pub const fn y(self) -> u16 {
        self.y
    }
    pub const fn depth(self) -> TextureDepth {
        self.depth
    }
    pub const fn uv_word(self, semi_trans: u8) -> u16 {
        let tx = (self.x / 64) & 0x0f;
        let ty = if self.y == 256 { 1 } else { 0 };
        let d = (self.depth as u16) << 7;
        tx | (ty << 4) | (((semi_trans & 3) as u16) << 5) | d
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Clut {
    x: u16,
    y: u16,
}

impl Clut {
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }
    pub const fn x(self) -> u16 {
        self.x
    }
    pub const fn y(self) -> u16 {
        self.y
    }
    pub const fn uv_word(self) -> u16 {
        let cx = (self.x / 16) & 0x3f;
        let cy = self.y & 0x1ff;
        cx | (cy << 6)
    }
}

pub fn upload_bytes(_rect: VramRect, _data: &[u8]) {}
pub fn upload_16bpp(_rect: VramRect, _pixels: &[u16]) {}
