//! PC-exclusive modern GPU renderer command recording.
//!
//! When the PC renderer is active the software PS1 rasterizer is skipped:
//! instead each primitive is recorded as floating-point screen-space vertices
//! with its current texture/draw state. The host uploads PS1 VRAM (texture
//! pages + CLUTs) as a GL integer texture and draws these triangles with
//! standard homogeneous perspective-correct interpolation, i.e. the modern
//! GPU/Minecraft rendering model rather than PS1 fixed-point affine mapping.

/// One recorded vertex in the PC framebuffer's native pixel space.
/// `w` is the homogeneous perspective weight: camera depth for projected
/// world geometry (so GL interpolates UVs perspective-correctly) or 1.0 for
/// screen-space 2D UI/sprites.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PcVertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub w: f32,
}

/// Per-primitive texture/draw state recorded from the PS1 GPU registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcState {
    pub tex: bool,
    /// 0 = 4bpp CLUT, 1 = 8bpp CLUT, 2/3 = 15bpp direct.
    pub depth: u8,
    /// Texture page base in VRAM halfwords / rows.
    pub page_x: i16,
    pub page_y: i16,
    /// CLUT base in VRAM halfwords / rows.
    pub clut_x: i16,
    pub clut_y: i16,
    /// GP0(E2) texture window in texel units (already `<< 3`).
    pub mask_x: i16,
    pub mask_y: i16,
    pub off_x: i16,
    pub off_y: i16,
    /// Raw texture (tint modulation disabled).
    pub raw: bool,
    /// Textured semi-transparency: blend only texels with VRAM bit 15 set.
    pub semi: bool,
    /// Blend mode: 0 opaque, 1 average, 2 add, 3 subtract, 4 add-quarter.
    pub blend: u8,
    /// Bilinear texture filtering (world geometry only; 2D UI stays crisp).
    pub filter: bool,
    /// Drawing-area clip rectangle in local native pixel coordinates,
    /// inclusive `[left, top, right, bottom]`.
    pub clip: [i16; 4],
    /// Double-buffer target index (0 = VRAM rows 0..239, 1 = rows 240..479).
    pub target: u8,
}

/// One recorded primitive: either a triangle (count 3) or quad (count 4).
/// Quads use the PS1 vertex order and are split as (v1,v3,v2) + (v0,v1,v2).
#[derive(Clone, Copy, Debug)]
pub struct PcDraw {
    pub verts: [PcVertex; 4],
    pub count: u8,
    pub state: PcState,
}

#[inline]
pub fn blend_bits(mode: super::BlendMode) -> u8 {
    match mode {
        super::BlendMode::Opaque => 0,
        super::BlendMode::Average => 1,
        super::BlendMode::Add => 2,
        super::BlendMode::Sub => 3,
        super::BlendMode::AddQuarter => 4,
    }
}
