//! PC-exclusive enhanced rendering: internal resolution scaling, subpixel
//! geometry correction and optional perspective-correct/bilinear texturing.
//!
//! The faithful PS1 rasterizer stays untouched for scale 1 with enhancements
//! off. When enabled, draw commands are rasterised into a scaled 15-bit
//! framebuffer mirror of the VRAM screen region (x < 320), using the
//! high-precision GTE vertex cache from `voxide-pgxp` when geometry correction
//! is on. VRAM itself remains the native 1 MiB texture store; fills, uploads
//! and VRAM copies are mirrored into the scaled buffer so non-polygon screens
//! (loading frames, clears) stay coherent.

use super::blend::{
    blend_pixel, dither_rgb, modulate_tint, modulate_tint_dithered, rgb24_to_bgr15, split_tint,
    BlendMode, RAW_TEXTURE_TINT,
};
use super::{Gpu, TexSampler, VRAM_HEIGHT, VRAM_WIDTH};

/// Native screen region mirrored at high resolution (the PS1 game renders
/// 320x240 double-buffered inside VRAM y 0..480).
const ENH_W: usize = 320;
/// Native-width 16:9 widescreen framebuffer (426x240 at scale 1).
const ENH_WIDE: usize = 426;
const ENH_H: usize = 512;

pub struct Enhanced {
    scale: usize,
    geometry: bool,
    filter: bool,
    wide: bool,
    pixels: Vec<u16>,
    width: usize,
    height: usize,
}

impl Default for Enhanced {
    fn default() -> Self {
        Self::new()
    }
}

impl Enhanced {
    pub fn new() -> Self {
        Self {
            scale: 1,
            geometry: false,
            filter: false,
            wide: false,
            pixels: Vec::new(),
            width: 0,
            height: 0,
        }
    }

    #[inline]
    pub fn enabled(&self) -> bool {
        self.scale > 1 || self.geometry || self.filter || self.wide
    }

    pub fn configure(&mut self, scale: u32, geometry: bool, filter: bool, wide: bool) {
        let scale = scale.clamp(1, 4) as usize;
        self.geometry = geometry;
        self.filter = filter;
        self.scale = scale;
        self.wide = wide;
        let native_w = if wide { ENH_WIDE } else { ENH_W };
        self.width = native_w * scale;
        self.height = ENH_H * scale;
        if self.enabled() {
            let len = self.width * self.height;
            if self.pixels.len() != len || scale != 1 && self.pixels.len() != len {
                self.pixels = vec![0u16; len];
            }
        } else {
            self.pixels.clear();
        }
    }

    fn sync_rect(&mut self, words: &[u16], x: u16, y: u16, w: u16, h: u16) {
        if !self.enabled() || self.pixels.is_empty() {
            return;
        }
        // Wide framebuffers extend to x=426, over VRAM's texture/font pages
        // (x>=320). Texture uploads land there and must not be mirrored into
        // the visible framebuffer; fills/copies of the active frame still are.
        let s = self.scale;
        let sw = self.width;
        let native_w = sw / s;
        for row in 0..usize::from(h) {
            let sy = ((usize::from(y) + row) % VRAM_HEIGHT) as usize;
            for col in 0..usize::from(w) {
                let sx = (usize::from(x) + col) % VRAM_WIDTH;
                if sx >= native_w {
                    continue;
                }
                let px = words[sy * VRAM_WIDTH + sx];
                let base_y = sy * s;
                let base_x = sx * s;
                for dy in 0..s {
                    let line = (base_y + dy) * sw;
                    for dx in 0..s {
                        self.pixels[line + base_x + dx] = px;
                    }
                }
            }
        }
    }
}

/// Per-primitive state copied out of the GPU before drawing into the scaled
/// framebuffer.
#[derive(Clone, Copy)]
pub(super) struct EnhParams {
    pub scale: usize,
    pub width: usize,
    pub height: usize,
    pub geometry: bool,
    pub filter: bool,
    pub draw_left: i32,
    pub draw_top: i32,
    pub draw_right: i32,
    pub draw_bottom: i32,
    pub draw_offset_x: i32,
    pub draw_offset_y: i32,
    pub mask_check: bool,
    pub mask_set: bool,
    pub dither: bool,
    pub flip_x: bool,
    pub flip_y: bool,
}

impl EnhParams {
    #[inline]
    fn clip_bounds(&self) -> (i32, i32, i32, i32) {
        let s = self.scale as i32;
        let l = (self.draw_left * s).max(0);
        let t = (self.draw_top * s).max(0);
        let r = ((self.draw_right + 1) * s - 1).min(self.width as i32 - 1);
        let b = ((self.draw_bottom + 1) * s - 1).min(self.height as i32 - 1);
        (l, t, r, b)
    }
}

fn edge(ax: f64, ay: f64, bx: f64, by: f64, px: f64, py: f64) -> f64 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

#[inline]
fn resolve_vertex(p: (i32, i32), pp: &EnhParams) -> (f64, f64, Option<f64>) {
    let lx = p.0 - pp.draw_offset_x;
    let ly = p.1 - pp.draw_offset_y;
    let (x, y, depth) = if pp.geometry {
        match voxide_pgxp::lookup(lx, ly) {
            Some((hx, hy, d)) => (
                hx + pp.draw_offset_x as f64,
                hy + pp.draw_offset_y as f64,
                if d > 0.0 { Some(d) } else { None },
            ),
            None => (p.0 as f64, p.1 as f64, None),
        }
    } else {
        (p.0 as f64, p.1 as f64, None)
    };
    let s = pp.scale as f64;
    (x * s, y * s, depth)
}

impl Enhanced {
    #[inline]
    fn native_from_high(&self, hx: i32, hy: i32) -> (i32, i32) {
        let s = self.scale as f64;
        (
            ((hx as f64 + 0.5) / s).floor() as i32,
            ((hy as f64 + 0.5) / s).floor() as i32,
        )
    }

    fn plot_high(&mut self, pp: &EnhParams, hx: i32, hy: i32, fg: u16, mode: BlendMode) {
        if hx < 0 || hy < 0 || hx as usize >= self.width || hy as usize >= self.height {
            return;
        }
        let idx = hy as usize * self.width + hx as usize;
        let existing = self.pixels[idx];
        if pp.mask_check && existing & 0x8000 != 0 {
            return;
        }
        let pixel = if mode == BlendMode::Opaque {
            fg
        } else {
            blend_pixel(existing, fg, mode)
        };
        self.pixels[idx] = if pp.mask_set { pixel | 0x8000 } else { pixel };
    }

    fn sample_nearest(
        &self,
        vram: &[u16],
        tex: &TexSampler,
        clut: &[u16; 256],
        u: f64,
        v: f64,
    ) -> Option<u16> {
        let uu = u.floor() as i32 as u16;
        let vv = v.floor() as i32 as u16;
        tex.sample(vram, clut, uu, vv)
    }

    fn sample_texel(
        &self,
        vram: &[u16],
        tex: &TexSampler,
        clut: &[u16; 256],
        u: f64,
        v: f64,
        filter: bool,
    ) -> Option<u16> {
        if !filter {
            return self.sample_nearest(vram, tex, clut, u, v);
        }
        let uu = u - 0.5;
        let vv = v - 0.5;
        let kx = uu.floor();
        let ky = vv.floor();
        let fx = uu - kx;
        let fy = vv - ky;
        let mut sum_r = 0.0f64;
        let mut sum_g = 0.0f64;
        let mut sum_b = 0.0f64;
        let mut sum_stp = 0.0f64;
        let mut sum_w = 0.0f64;
        for j in 0..2 {
            for i in 0..2 {
                let w = if i == 0 { 1.0 - fx } else { fx } * if j == 0 { 1.0 - fy } else { fy };
                if w <= 0.0 {
                    continue;
                }
                let ux = (kx as i64 + i) as u16;
                let vy = (ky as i64 + j) as u16;
                if let Some(t) = tex.sample(vram, clut, ux, vy) {
                    let r = (t & 0x1f) as f64;
                    let g = ((t >> 5) & 0x1f) as f64;
                    let b = ((t >> 10) & 0x1f) as f64;
                    sum_r += r * w;
                    sum_g += g * w;
                    sum_b += b * w;
                    if t & 0x8000 != 0 {
                        sum_stp += w;
                    }
                    sum_w += w;
                }
            }
        }
        if sum_w <= 0.0 {
            return None;
        }
        let r = (sum_r / sum_w).round().clamp(0.0, 31.0) as u16;
        let g = (sum_g / sum_w).round().clamp(0.0, 31.0) as u16;
        let b = (sum_b / sum_w).round().clamp(0.0, 31.0) as u16;
        let stp = if sum_stp / sum_w >= 0.5 { 0x8000 } else { 0 };
        Some(r | (g << 5) | (b << 10) | stp)
    }
}

enum TriMode {
    Mono {
        color: u16,
        mode: BlendMode,
    },
    Shaded {
        cols: [u32; 3],
        mode: BlendMode,
    },
    Textured {
        uvs: [(u16, u16); 3],
        tint: (u32, u32, u32),
        raw: bool,
        gouraud: Option<[u32; 3]>,
        semi: bool,
        blend: BlendMode,
    },
}

impl Enhanced {
    #[allow(clippy::too_many_arguments)]
    fn draw_tri_internal(
        &mut self,
        vram: &[u16],
        tex: Option<&TexSampler>,
        clut: &[u16; 256],
        pp: &EnhParams,
        verts: [(i32, i32); 3],
        mode: &TriMode,
        exclude_edge: Option<usize>,
    ) {
        let s = self.scale;
        let rv = [
            resolve_vertex(verts[0], pp),
            resolve_vertex(verts[1], pp),
            resolve_vertex(verts[2], pp),
        ];
        let p = [(rv[0].0, rv[0].1), (rv[1].0, rv[1].1), (rv[2].0, rv[2].1)];
        let area = edge(p[0].0, p[0].1, p[1].0, p[1].1, p[2].0, p[2].1);
        if area.abs() < 1e-9 {
            return;
        }
        let sign = if area > 0.0 { 1.0 } else { -1.0 };
        let inv_abs_area = 1.0 / (area * sign);
        let mut top_left = [false; 3];
        for i in 0..3 {
            let a = (i + 1) % 3;
            let b = (i + 2) % 3;
            let mut dx = p[b].0 - p[a].0;
            let mut dy = p[b].1 - p[a].1;
            if sign < 0.0 {
                dx = -dx;
                dy = -dy;
            }
            top_left[i] = dy > 0.0 || (dy == 0.0 && dx < 0.0);
        }
        let (clip_l, clip_t, clip_r, clip_b) = pp.clip_bounds();
        if clip_l > clip_r || clip_t > clip_b {
            return;
        }
        let min_x = p[0].0.min(p[1].0).min(p[2].0);
        let max_x = p[0].0.max(p[1].0).max(p[2].0);
        let min_y = p[0].1.min(p[1].1).min(p[2].1);
        let max_y = p[0].1.max(p[1].1).max(p[2].1);
        let x0 = (min_x.floor() as i32 - 1).max(clip_l);
        let x1 = (max_x.ceil() as i32 + 1).min(clip_r);
        let y0 = (min_y.floor() as i32 - 1).max(clip_t);
        let y1 = (max_y.ceil() as i32 + 1).min(clip_b);
        if x0 > x1 || y0 > y1 {
            return;
        }

        let use_persp = pp.geometry
            && matches!(mode, TriMode::Textured { .. })
            && rv.iter().all(|r| r.2.is_some());
        let iw = [
            rv[0].2.map(|d| 1.0 / d).unwrap_or(1.0),
            rv[1].2.map(|d| 1.0 / d).unwrap_or(1.0),
            rv[2].2.map(|d| 1.0 / d).unwrap_or(1.0),
        ];

        let cols = match mode {
            TriMode::Shaded { cols, .. } => [
                [
                    (cols[0] & 0xff) as f64,
                    ((cols[0] >> 8) & 0xff) as f64,
                    ((cols[0] >> 16) & 0xff) as f64,
                ],
                [
                    (cols[1] & 0xff) as f64,
                    ((cols[1] >> 8) & 0xff) as f64,
                    ((cols[1] >> 16) & 0xff) as f64,
                ],
                [
                    (cols[2] & 0xff) as f64,
                    ((cols[2] >> 8) & 0xff) as f64,
                    ((cols[2] >> 16) & 0xff) as f64,
                ],
            ],
            TriMode::Textured {
                gouraud: Some(cols),
                ..
            } => [
                [
                    (cols[0] & 0xff) as f64,
                    ((cols[0] >> 8) & 0xff) as f64,
                    ((cols[0] >> 16) & 0xff) as f64,
                ],
                [
                    (cols[1] & 0xff) as f64,
                    ((cols[1] >> 8) & 0xff) as f64,
                    ((cols[1] >> 16) & 0xff) as f64,
                ],
                [
                    (cols[2] & 0xff) as f64,
                    ((cols[2] >> 8) & 0xff) as f64,
                    ((cols[2] >> 16) & 0xff) as f64,
                ],
            ],
            _ => [[0.0; 3]; 3],
        };

        let ((u0, v0), (u1, v1), (u2, v2)) = match mode {
            TriMode::Textured { uvs, .. } => (
                (uvs[0].0 as f64, uvs[0].1 as f64),
                (uvs[1].0 as f64, uvs[1].1 as f64),
                (uvs[2].0 as f64, uvs[2].1 as f64),
            ),
            _ => ((0.0, 0.0), (0.0, 0.0), (0.0, 0.0)),
        };

        for py in y0..=y1 {
            let cy = py as f64 + 0.5;
            for px in x0..=x1 {
                let cx = px as f64 + 0.5;
                let e = [
                    edge(p[1].0, p[1].1, p[2].0, p[2].1, cx, cy) * sign,
                    edge(p[2].0, p[2].1, p[0].0, p[0].1, cx, cy) * sign,
                    edge(p[0].0, p[0].1, p[1].0, p[1].1, cx, cy) * sign,
                ];
                const EPS: f64 = 1e-6;
                let mut inside = true;
                for i in 0..3 {
                    if e[i] < -EPS {
                        inside = false;
                        break;
                    }
                    if e[i] <= EPS && !top_left[i] {
                        inside = false;
                        break;
                    }
                }
                if !inside {
                    continue;
                }
                if let Some(k) = exclude_edge {
                    if e[k] <= EPS {
                        continue;
                    }
                }
                let l0 = e[0] * inv_abs_area;
                let l1 = e[1] * inv_abs_area;
                let l2 = e[2] * inv_abs_area;
                let (nx, ny) = self.native_from_high(px, py);
                match mode {
                    TriMode::Mono { color, mode } => {
                        self.plot_high(pp, px, py, *color, *mode);
                    }
                    TriMode::Shaded { mode, .. } => {
                        let r = l0 * cols[0][0] + l1 * cols[1][0] + l2 * cols[2][0];
                        let g = l0 * cols[0][1] + l1 * cols[1][1] + l2 * cols[2][1];
                        let b = l0 * cols[0][2] + l1 * cols[1][2] + l2 * cols[2][2];
                        let (rr, gg, bb) = (
                            r.round().clamp(0.0, 255.0) as i32,
                            g.round().clamp(0.0, 255.0) as i32,
                            b.round().clamp(0.0, 255.0) as i32,
                        );
                        let color = if pp.dither {
                            dither_rgb(rr, gg, bb, nx, ny)
                        } else {
                            rgb24_to_bgr15(
                                rr as u32 | ((gg as u32) << 8) | ((bb as u32) << 16),
                            )
                        };
                        self.plot_high(pp, px, py, color, *mode);
                    }
                    TriMode::Textured {
                        tint,
                        raw,
                        gouraud,
                        semi,
                        blend,
                        ..
                    } => {
                        let (u, v) = if use_persp {
                            let denom = l0 * iw[0] + l1 * iw[1] + l2 * iw[2];
                            if denom.abs() > 1e-12 {
                                let w0 = l0 * iw[0] / denom;
                                let w1 = l1 * iw[1] / denom;
                                let w2 = l2 * iw[2] / denom;
                                (
                                    u0 * w0 + u1 * w1 + u2 * w2,
                                    v0 * w0 + v1 * w1 + v2 * w2,
                                )
                            } else {
                                (u0 * l0 + u1 * l1 + u2 * l2, v0 * l0 + v1 * l1 + v2 * l2)
                            }
                        } else {
                            (u0 * l0 + u1 * l1 + u2 * l2, v0 * l0 + v1 * l1 + v2 * l2)
                        };
                        let Some(tex) = tex else { continue };
                        let Some(texel) = self.sample_texel(vram, tex, clut, u, v, pp.filter)
                        else {
                            continue;
                        };
                        let shaded = if *raw {
                            texel
                        } else if let Some(gc) = gouraud {
                            let cr = (l0 * cols[0][0] + l1 * cols[1][0] + l2 * cols[2][0])
                                .round()
                                .clamp(0.0, 255.0) as u32;
                            let cg = (l0 * cols[0][1] + l1 * cols[1][1] + l2 * cols[2][1])
                                .round()
                                .clamp(0.0, 255.0) as u32;
                            let cb = (l0 * cols[0][2] + l1 * cols[1][2] + l2 * cols[2][2])
                                .round()
                                .clamp(0.0, 255.0) as u32;
                            if pp.dither {
                                modulate_tint_dithered(texel, cr, cg, cb, nx, ny)
                            } else {
                                modulate_tint(texel, cr, cg, cb)
                            }
                        } else if pp.dither {
                            modulate_tint_dithered(texel, tint.0, tint.1, tint.2, nx, ny)
                        } else {
                            modulate_tint(texel, tint.0, tint.1, tint.2)
                        };
                        let mode = if *semi && (texel & 0x8000) != 0 {
                            *blend
                        } else {
                            BlendMode::Opaque
                        };
                        self.plot_high(pp, px, py, shaded, mode);
                    }
                }
                let _ = (s, iw, cols, nx, ny);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_axis_aligned_textured_quad(
        &mut self,
        vram: &[u16],
        tex: &TexSampler,
        clut: &[u16; 256],
        pp: &EnhParams,
        v: [(i32, i32); 4],
        uvs: [(u16, u16); 4],
        tint: (u32, u32, u32),
        raw: bool,
        gouraud: Option<[u32; 4]>,
        semi: bool,
        blend: BlendMode,
    ) {
        let (v0, v1, v2) = (v[0], v[1], v[2]);
        let dx = (v1.0 - v0.0) as f64;
        let dy = (v2.1 - v0.1) as f64;
        if dx == 0.0 || dy == 0.0 {
            return;
        }
        let s = pp.scale as i32;
        let nx0 = v0.0.min(v1.0).max(pp.draw_left).max(0);
        let native_w = pp.width as i32 / pp.scale.max(1) as i32;
        let native_h = pp.height as i32 / pp.scale.max(1) as i32;
        let nx1 = (v0.0.max(v1.0) - 1)
            .min(pp.draw_right)
            .min(native_w - 1);
        let ny0 = v0.1.min(v2.1).max(pp.draw_top).max(0)
            .min(v0.1.max(v2.1) - 1);
        let ny1 = (v0.1.max(v2.1) - 1)
            .min(pp.draw_bottom)
            .min(native_h - 1);
        if nx0 > nx1 || ny0 > ny1 {
            return;
        }
        let (u0, vv0) = (uvs[0].0 as f64, uvs[0].1 as f64);
        let du_dx = (uvs[1].0 as f64 - u0) / dx;
        let dv_dy = (uvs[2].1 as f64 - vv0) / dy;
        let u_dy = (uvs[2].0 as f64 - u0) / dy;
        let v_dx = (uvs[1].1 as f64 - vv0) / dx;
        let cols = gouraud.map(|c| {
            [
                [
                    (c[0] & 0xff) as f64,
                    ((c[0] >> 8) & 0xff) as f64,
                    ((c[0] >> 16) & 0xff) as f64,
                ],
                [
                    (c[1] & 0xff) as f64,
                    ((c[1] >> 8) & 0xff) as f64,
                    ((c[1] >> 16) & 0xff) as f64,
                ],
                [
                    (c[2] & 0xff) as f64,
                    ((c[2] >> 8) & 0xff) as f64,
                    ((c[2] >> 16) & 0xff) as f64,
                ],
            ]
        });
        for py in ny0..=ny1 {
            let ty = (py - v0.1) as f64;
            for px in nx0..=nx1 {
                let tx = (px - v0.0) as f64;
                // PS1 attribute planes seed texel coordinates with +0.5 and
                // sample once per native pixel; doing the same keeps scaled
                // bitmap-font glyphs identical (crisp) at higher resolutions.
                let u = u0 + 0.5 + tx * du_dx + ty * u_dy;
                let vv = vv0 + 0.5 + tx * v_dx + ty * dv_dy;
                let Some(texel) = self.sample_texel(vram, tex, clut, u, vv, pp.filter) else {
                    continue;
                };
                let shaded = if raw {
                    texel
                } else if let Some(c) = cols {
                    let fx = tx / dx;
                    let fy = ty / dy;
                    let cr = (c[0][0] + (c[1][0] - c[0][0]) * fx + (c[2][0] - c[0][0]) * fy)
                        .round()
                        .clamp(0.0, 255.0) as u32;
                    let cg = (c[0][1] + (c[1][1] - c[0][1]) * fx + (c[2][1] - c[0][1]) * fy)
                        .round()
                        .clamp(0.0, 255.0) as u32;
                    let cb = (c[0][2] + (c[1][2] - c[0][2]) * fx + (c[2][2] - c[0][2]) * fy)
                        .round()
                        .clamp(0.0, 255.0) as u32;
                    if pp.dither {
                        modulate_tint_dithered(texel, cr, cg, cb, px, py)
                    } else {
                        modulate_tint(texel, cr, cg, cb)
                    }
                } else if pp.dither {
                    modulate_tint_dithered(texel, tint.0, tint.1, tint.2, px, py)
                } else {
                    modulate_tint(texel, tint.0, tint.1, tint.2)
                };
                let mode = if semi && (texel & 0x8000) != 0 {
                    blend
                } else {
                    BlendMode::Opaque
                };
                for sy in 0..s {
                    let hy = py * s + sy;
                    for sx in 0..s {
                        let hx = px * s + sx;
                        self.plot_high(pp, hx, hy, shaded, mode);
                    }
                }
            }
        }
    }

    fn draw_quad_internal(
        &mut self,
        vram: &[u16],
        tex: Option<&TexSampler>,
        clut: &[u16; 256],
        pp: &EnhParams,
        verts: [(i32, i32); 4],
        mode: QuadMode,
    ) {
        // PS1 quad split: (v1,v3,v2) first (owns the shared diagonal), then
        // (v0,v1,v2) with the shared edge excluded so blending never doubles
        // the diagonal.
        let (mode_a, mode_b) = match &mode {
            QuadMode::Mono { color, blend } => (
                TriMode::Mono {
                    color: *color,
                    mode: *blend,
                },
                TriMode::Mono {
                    color: *color,
                    mode: *blend,
                },
            ),
            QuadMode::Shaded { cols, blend } => (
                TriMode::Shaded {
                    cols: [cols[1], cols[3], cols[2]],
                    mode: *blend,
                },
                TriMode::Shaded {
                    cols: [cols[0], cols[1], cols[2]],
                    mode: *blend,
                },
            ),
            QuadMode::Textured {
                uvs,
                tint,
                raw,
                gouraud,
                semi,
                blend,
            } => (
                TriMode::Textured {
                    uvs: [uvs[1], uvs[3], uvs[2]],
                    tint: *tint,
                    raw: *raw,
                    gouraud: gouraud.map(|c| [c[1], c[3], c[2]]),
                    semi: *semi,
                    blend: *blend,
                },
                TriMode::Textured {
                    uvs: [uvs[0], uvs[1], uvs[2]],
                    tint: *tint,
                    raw: *raw,
                    gouraud: gouraud.map(|c| [c[0], c[1], c[2]]),
                    semi: *semi,
                    blend: *blend,
                },
            ),
        };
        self.draw_tri_internal(
            vram,
            tex,
            clut,
            pp,
            [verts[1], verts[3], verts[2]],
            &mode_a,
            None,
        );
        self.draw_tri_internal(
            vram,
            tex,
            clut,
            pp,
            [verts[0], verts[1], verts[2]],
            &mode_b,
            None,
        );
    }
}

enum QuadMode {
    Mono {
        color: u16,
        blend: BlendMode,
    },
    Shaded {
        cols: [u32; 4],
        blend: BlendMode,
    },
    Textured {
        uvs: [(u16, u16); 4],
        tint: (u32, u32, u32),
        raw: bool,
        gouraud: Option<[u32; 4]>,
        semi: bool,
        blend: BlendMode,
    },
}

impl Gpu {
    pub fn set_enhanced(&mut self, scale: u32, geometry: bool, filter: bool, wide: bool) {
        self.enhanced.configure(scale, geometry, filter, wide);
    }

    #[inline]
    fn enh_params(&self, blend_unused: BlendMode) -> EnhParams {
        let _ = blend_unused;
        EnhParams {
            scale: self.enhanced.scale,
            width: self.enhanced.width,
            height: self.enhanced.height,
            geometry: self.enhanced.geometry,
            filter: self.enhanced.filter,
            draw_left: self.draw_area_left as i32,
            draw_top: self.draw_area_top as i32,
            draw_right: self.draw_area_right as i32,
            draw_bottom: self.draw_area_bottom as i32,
            draw_offset_x: self.draw_offset_x,
            draw_offset_y: self.draw_offset_y,
            mask_check: self.mask_check_before_draw,
            mask_set: self.mask_set_on_draw,
            dither: self.dither_enabled,
            flip_x: self.tex_rect_flip_x,
            flip_y: self.tex_rect_flip_y,
        }
    }

    pub(super) fn enh_clear_sync(&mut self, x: u16, y: u16, w: u16, h: u16) {
        if self.enhanced.enabled() {
            let enhanced = &mut self.enhanced;
            let words = self.vram.words();
            enhanced.sync_rect(words, x, y, w, h);
        }
    }

    pub(super) fn enh_draw_line(
        &mut self,
        v0: (i32, i32),
        v1: (i32, i32),
        c0: u32,
        c1: u32,
        blend: BlendMode,
        shaded: bool,
        mono_color: u16,
    ) {
        let pp = self.enh_params(blend);
        let s = pp.scale as f64;
        let a = ((v0.0 as f64 + 0.5) * s, (v0.1 as f64 + 0.5) * s);
        let b = ((v1.0 as f64 + 0.5) * s, (v1.1 as f64 + 0.5) * s);
        let (clip_l, clip_t, clip_r, clip_b) = pp.clip_bounds();
        if clip_l > clip_r || clip_t > clip_b {
            return;
        }
        let half = s * 0.5 + 1e-6;
        let min_x = (a.0.min(b.0) - half).floor() as i32;
        let max_x = (a.0.max(b.0) + half).ceil() as i32;
        let min_y = (a.1.min(b.1) - half).floor() as i32;
        let max_y = (a.1.max(b.1) + half).ceil() as i32;
        let x0 = min_x.max(clip_l);
        let x1 = max_x.min(clip_r);
        let y0 = min_y.max(clip_t);
        let y1 = max_y.min(clip_b);
        if x0 > x1 || y0 > y1 {
            return;
        }
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let len2 = dx * dx + dy * dy;
        let ch = |c: u32, sh: u32| ((c >> sh) & 0xff) as f64;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let cx = px as f64 + 0.5;
                let cy = py as f64 + 0.5;
                let t = if len2 > 1e-12 {
                    ((cx - a.0) * dx + (cy - a.1) * dy) / len2
                } else {
                    0.0
                };
                let tc = t.clamp(0.0, 1.0);
                let qx = a.0 + dx * tc;
                let qy = a.1 + dy * tc;
                let dist2 = (cx - qx) * (cx - qx) + (cy - qy) * (cy - qy);
                if dist2 > half * half {
                    continue;
                }
                let (nx, ny) = self.enhanced.native_from_high(px, py);
                let color = if shaded {
                    let r = ch(c0, 0) + (ch(c1, 0) - ch(c0, 0)) * tc;
                    let g = ch(c0, 8) + (ch(c1, 8) - ch(c0, 8)) * tc;
                    let bl = ch(c0, 16) + (ch(c1, 16) - ch(c0, 16)) * tc;
                    let (rr, gg, bb) = (
                        r.round().clamp(0.0, 255.0) as i32,
                        g.round().clamp(0.0, 255.0) as i32,
                        bl.round().clamp(0.0, 255.0) as i32,
                    );
                    if pp.dither {
                        dither_rgb(rr, gg, bb, nx, ny)
                    } else {
                        rgb24_to_bgr15(rr as u32 | ((gg as u32) << 8) | ((bb as u32) << 16))
                    }
                } else {
                    mono_color
                };
                self.enhanced.plot_high(&pp, px, py, color, blend);
            }
        }
    }

    pub(super) fn enh_paint_rect_at_uv(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u16,
        blend: BlendMode,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let pp = self.enh_params(blend);
        let (clip_l, clip_t, clip_r, clip_b) = pp.clip_bounds();
        let s = pp.scale as i32;
        let x0 = (x * s).max(clip_l);
        let y0 = (y * s).max(clip_t);
        let x1 = ((x + w) * s - 1).min(clip_r);
        let y1 = ((y + h) * s - 1).min(clip_b);
        for py in y0..=y1 {
            for px in x0..=x1 {
                self.enhanced.plot_high(&pp, px, py, color, blend);
            }
        }
    }

    pub(super) fn enh_paint_textured_rect(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        u0: u16,
        v0: u16,
        semi: bool,
        tint: (u32, u32, u32),
        blend: BlendMode,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        let pp = self.enh_params(blend);
        let (clip_l, clip_t, clip_r, clip_b) = pp.clip_bounds();
        let s = pp.scale as i32;
        let x0 = (x * s).max(clip_l);
        let y0 = (y * s).max(clip_t);
        let x1 = ((x + w) * s - 1).min(clip_r);
        let y1 = ((y + h) * s - 1).min(clip_b);
        if x0 > x1 || y0 > y1 {
            return;
        }
        let raw = tint == RAW_TEXTURE_TINT;
        let tex = self.sampler();
        let clut = self.clut_cache;
        let sf = pp.scale as f64;
        for py in y0..=y1 {
            let dest_y = (py as f64 + 0.5) / sf - y as f64;
            let v = if pp.flip_y {
                v0 as f64 + 1.0 - dest_y
            } else {
                v0 as f64 + dest_y
            };
            for px in x0..=x1 {
                let dest_x = (px as f64 + 0.5) / sf - x as f64;
                let u = if pp.flip_x {
                    u0 as f64 + 2.0 - dest_x
                } else {
                    u0 as f64 + dest_x
                };
                let Some(texel) =
                    self.enhanced
                        .sample_texel(self.vram.words(), &tex, &clut, u, v, pp.filter)
                else {
                    continue;
                };
                let shaded = if raw {
                    texel
                } else {
                    modulate_tint(texel, tint.0, tint.1, tint.2)
                };
                let mode = if semi && (texel & 0x8000) != 0 {
                    blend
                } else {
                    BlendMode::Opaque
                };
                self.enhanced.plot_high(&pp, px, py, shaded, mode);
            }
        }
    }

    pub(super) fn enh_draw_mono_tri(
        &mut self,
        v: [(i32, i32); 3],
        color: u16,
        blend: BlendMode,
    ) {
        // Untextured primitives are 2D UI/HUD (hearts, armor, bars, panels,
        // buttons) or sky/mob boxes; never let 2D vertices alias onto cached
        // world GTE vertices.
        let mut pp = self.enh_params(blend);
        pp.geometry = false;
        let mode = TriMode::Mono { color, mode: blend };
        let enhanced = &mut self.enhanced;
        let words = self.vram.words();
        enhanced.draw_tri_internal(words, None, &[0; 256], &pp, v, &mode, None);
    }

    pub(super) fn enh_draw_shaded_tri(
        &mut self,
        v: [(i32, i32); 3],
        cols: [u32; 3],
        blend: BlendMode,
    ) {
        let mut pp = self.enh_params(blend);
        pp.geometry = false;
        let mode = TriMode::Shaded { cols, mode: blend };
        let enhanced = &mut self.enhanced;
        let words = self.vram.words();
        enhanced.draw_tri_internal(words, None, &[0; 256], &pp, v, &mode, None);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn enh_draw_textured_tri(
        &mut self,
        v: [(i32, i32); 3],
        uvs: [(u16, u16); 3],
        tint: (u32, u32, u32),
        raw: bool,
        gouraud: Option<[u32; 3]>,
        semi: bool,
        blend: BlendMode,
    ) {
        let pp = self.enh_params(blend);
        let tex = self.sampler();
        let clut = self.clut_cache;
        let mode = TriMode::Textured {
            uvs,
            tint,
            raw,
            gouraud,
            semi,
            blend,
        };
        let enhanced = &mut self.enhanced;
        let words = self.vram.words();
        enhanced.draw_tri_internal(words, Some(&tex), &clut, &pp, v, &mode, None);
    }

    pub(super) fn enh_draw_mono_quad(
        &mut self,
        v: [(i32, i32); 4],
        color: u16,
        blend: BlendMode,
    ) {
        let mut pp = self.enh_params(blend);
        pp.geometry = false;
        let mode = QuadMode::Mono { color, blend };
        let enhanced = &mut self.enhanced;
        let words = self.vram.words();
        enhanced.draw_quad_internal(words, None, &[0; 256], &pp, v, mode);
    }

    pub(super) fn enh_draw_shaded_quad(
        &mut self,
        v: [(i32, i32); 4],
        cols: [u32; 4],
        blend: BlendMode,
    ) {
        let mut pp = self.enh_params(blend);
        pp.geometry = false;
        let mode = QuadMode::Shaded { cols, blend };
        let enhanced = &mut self.enhanced;
        let words = self.vram.words();
        enhanced.draw_quad_internal(words, None, &[0; 256], &pp, v, mode);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn enh_draw_textured_quad(
        &mut self,
        v: [(i32, i32); 4],
        uvs: [(u16, u16); 4],
        tint: (u32, u32, u32),
        raw: bool,
        gouraud: Option<[u32; 4]>,
        semi: bool,
        blend: BlendMode,
        clut_word: u16,
    ) {
        self.update_clut_if_needed(clut_word);
        let mut pp = self.enh_params(blend);
        // Screen-axis-aligned textured quads are 2D UI/text/sprites, not
        // projected terrain: keep native pixel vertices and sample at the
        // same native pixel UVs as the PS1 GPU.
        let axis_aligned =
            v[0].1 == v[1].1 && v[2].1 == v[3].1 && v[0].0 == v[2].0 && v[1].0 == v[3].0;
        // Axis-aligned 2D UI/text quads stay on the PS1 native-pixel path, but
        // if every corner has a PGXP projection (a real 3D face projected
        // axis-aligned), keep them on the geometry-corrected (perspective) path.
        let world_cached = pp.geometry
            && v.iter().all(|p| {
                voxide_pgxp::lookup(p.0 - pp.draw_offset_x, p.1 - pp.draw_offset_y).is_some()
            });
        if axis_aligned && !world_cached {
            pp.geometry = false;
            let tex = self.sampler();
            let clut = self.clut_cache;
            let enhanced = &mut self.enhanced;
            let words = self.vram.words();
            enhanced.draw_axis_aligned_textured_quad(
                words, &tex, &clut, &pp, v, uvs, tint, raw, gouraud, semi, blend,
            );
            return;
        }
        let tex = self.sampler();
        let clut = self.clut_cache;
        let mode = QuadMode::Textured {
            uvs,
            tint,
            raw,
            gouraud,
            semi,
            blend,
        };
        let enhanced = &mut self.enhanced;
        let words = self.vram.words();
        enhanced.draw_quad_internal(words, Some(&tex), &clut, &pp, v, mode);
    }

    /// High-resolution display extraction from the scaled framebuffer.
    /// Returns `None` when the enhanced path is disabled or the GPU is in a
    /// display mode it does not mirror (480i / 24bpp / outside the screen
    /// region).
    pub(super) fn display_rgba8_enhanced(&self) -> Option<(Vec<u8>, u32, u32)> {
        if !self.enhanced.enabled()
            || self.enhanced.pixels.is_empty()
            || self.display_height_480
            || self.display_24bpp
        {
            return None;
        }
        let da = self.display_area();
        let s = self.enhanced.scale as i32;
        let native_w = (self.enhanced.width / self.enhanced.scale) as u16;
        let native_h = (self.enhanced.height / self.enhanced.scale) as u16;
        let native_w_usize = usize::from(native_w);
        let native_h_usize = usize::from(native_h);
        let eff_h = da.height.min(native_h);
        let eff_w = if self.enhanced.wide {
            native_w
        } else {
            da.width.min(native_w)
        };
        if usize::from(da.x) + usize::from(eff_w) > native_w_usize
            || usize::from(da.y) + usize::from(eff_h) > native_h_usize
        {
            return None;
        }
        let w = i32::from(eff_w) * s;
        let h = i32::from(eff_h) * s;
        let off_x = (self.horizontal_display_offset_px() * s).clamp(-w, w);
        let off_y = (self.vertical_display_offset_px() * s).clamp(-h, h);
        let mut out = vec![0u8; (w * h * 4) as usize];
        let mut set_black_alpha = || {
            for px in out.chunks_exact_mut(4) {
                px[3] = 0xff;
            }
        };
        set_black_alpha();
        let src_w = self.enhanced.width;
        for dy in 0..h {
            let src_y = dy - off_y;
            if src_y < 0 || src_y >= h {
                continue;
            }
            let sy = usize::from(da.y) * s as usize + src_y as usize;
            for dx in 0..w {
                let src_x = dx - off_x;
                if src_x < 0 || src_x >= w {
                    continue;
                }
                let sx = usize::from(da.x) * s as usize + src_x as usize;
                let pixel = self.enhanced.pixels[sy * src_w + sx];
                let r = ((pixel & 0x1f) as u8) << 3;
                let g = (((pixel >> 5) & 0x1f) as u8) << 3;
                let b = (((pixel >> 10) & 0x1f) as u8) << 3;
                let at = ((dy * w + dx) * 4) as usize;
                out[at] = r | (r >> 5);
                out[at + 1] = g | (g >> 5);
                out[at + 2] = b | (b >> 5);
            }
        }
        Some((out, w as u32, h as u32))
    }
}
