//! Software renderer for the PC port: a 320x240 PS1-resolution framebuffer,
//! textured/z-buffered voxel terrain, shared atlas tiles, and 2D UI helpers.

use crate::blocks;
use crate::font;
use crate::shape;
use crate::terrain::{CH, CW, CWU, lidx};
use crate::world::{Pick, World};
use crate::{floor_div, kind_of, AIR, BLOCK};
use crate::tex;

pub const SCREEN_W: usize = 320;
pub const SCREEN_H: usize = 240;
pub const FOCAL: f32 = 178.0;

#[inline]
pub fn rgb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}
#[inline]
pub fn red(c: u32) -> u8 {
    ((c >> 16) & 255) as u8
}
#[inline]
pub fn green(c: u32) -> u8 {
    ((c >> 8) & 255) as u8
}
#[inline]
pub fn blue(c: u32) -> u8 {
    (c & 255) as u8
}

pub struct TileCache {
    pub px: Vec<[u32; 256]>,
    pub alpha: Vec<[bool; 256]>,
    pub flat: Vec<u32>,
}

pub const HIDE_TILE_BASE: usize = tex::MATERIAL_COUNT;

impl TileCache {
    pub fn hide_tile(face_tile: u8) -> u8 {
        (HIDE_TILE_BASE + face_tile as usize).min(255) as u8
    }

    pub fn new() -> Self {
        let n = HIDE_TILE_BASE + 64;
        let mut px = vec![[0u32; 256]; n];
        let mut alpha = vec![[false; 256]; n];
        let mut flat = vec![rgb(120, 120, 120); n];
        for t in 0..n {
            let mut rs = 0u32;
            let mut gs = 0u32;
            let mut bs = 0u32;
            let mut cnt = 0u32;
            for y in 0..16 {
                for x in 0..16 {
                    let i = y * 16 + x;
                    let texel = if t >= HIDE_TILE_BASE {
                        tex::host_hide_texel((t - HIDE_TILE_BASE) as u8, x, y)
                    } else {
                        tex::host_material_texel(t as u8, x, y)
                    };
                    if let Some((r, g, b)) = texel {
                        px[t][i] = rgb(r, g, b);
                        alpha[t][i] = true;
                        rs += r as u32;
                        gs += g as u32;
                        bs += b as u32;
                        cnt += 1;
                    } else {
                        alpha[t][i] = false;
                    }
                }
            }
            if cnt > 0 {
                flat[t] = rgb((rs / cnt) as u8, (gs / cnt) as u8, (bs / cnt) as u8);
            }
        }
        Self { px, alpha, flat }
    }
}

pub struct Fb {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    pub z: Vec<f32>,
}

impl Fb {
    pub fn new() -> Self {
        Self::new_sized(SCREEN_W, SCREEN_H)
    }

    /// Framebuffer of an arbitrary size (the map editor's 640x400 canvas).
    pub fn new_sized(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            px: vec![0xFF00_0000; w * h],
            z: vec![0.0; w * h],
        }
    }

    pub fn clear(&mut self, c: u32) {
        self.px.fill(c);
    }
    pub fn clear_z(&mut self) {
        self.z.fill(0.0);
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            self.px[y as usize * self.w + x as usize] = c;
        }
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, c: u32, a: f32) {
        if x < 0 || y < 0 || (x as usize) >= self.w || (y as usize) >= self.h {
            return;
        }
        let i = y as usize * self.w + x as usize;
        let d = self.px[i];
        let r = (red(d) as f32 * (1.0 - a) + red(c) as f32 * a) as u8;
        let g = (green(d) as f32 * (1.0 - a) + green(c) as f32 * a) as u8;
        let b = (blue(d) as f32 * (1.0 - a) + blue(c) as f32 * a) as u8;
        self.px[i] = rgb(r, g, b);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        // opaque fill over 3D: ignore z
        for yy in y0..y1 {
            let row = yy as usize * self.w;
            for xx in x0..x1 {
                self.px[row + xx as usize] = c;
            }
        }
    }

    pub fn blend_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32, a: f32) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w as i32);
        let y1 = (y + h).min(self.h as i32);
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.blend(xx, yy, c, a);
            }
        }
    }

    pub fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }

    pub fn line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: u32) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.put(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn text(&mut self, x: i32, y: i32, s: &str, c: (u8, u8, u8), scale: i32) {
        font::draw_text_shadow(&mut self.px, self.w, self.h, x, y, s, c, scale);
    }
    pub fn text_plain(&mut self, x: i32, y: i32, s: &str, c: (u8, u8, u8), scale: i32) {
        font::draw_text(&mut self.px, self.w, self.h, x, y, s, c, scale);
    }
    pub fn text_centered(&mut self, y: i32, s: &str, c: (u8, u8, u8), scale: i32) {
        let x = ((self.w as i32) - font::text_width(s, scale)) / 2;
        self.text(x, y, s, c, scale);
    }

    /// Draw a 16x16 atlas tile (icons and hotbar items) with optional tint.
    pub fn draw_tile(
        &mut self,
        cache: &TileCache,
        tile: u8,
        x: i32,
        y: i32,
        scale: i32,
        tint: (u8, u8, u8),
    ) {
        let t = (tile as usize).min(cache.px.len() - 1);
        for ty in 0..16 {
            for tx in 0..16 {
                let i = ty * 16 + tx;
                if !cache.alpha[t][i] {
                    continue;
                }
                let p = cache.px[t][i];
                let r = (red(p) as u32 * tint.0 as u32 / 128).min(255) as u8;
                let g = (green(p) as u32 * tint.1 as u32 / 128).min(255) as u8;
                let b = (blue(p) as u32 * tint.2 as u32 / 128).min(255) as u8;
                let col = rgb(r, g, b);
                if scale == 1 {
                    self.put(x + tx as i32, y + ty as i32, col);
                } else {
                    self.fill_rect(
                        x + tx as i32 * scale,
                        y + ty as i32 * scale,
                        scale,
                        scale,
                        col,
                    );
                }
            }
        }
    }

    pub fn draw_scaled_pixel_buffer(&mut self, src: &[u32], sw: usize, sh: usize, dst: &mut [u32], dw: usize, dh: usize) {
        // nearest-neighbour blit (used by SDL texture path if needed)
        for y in 0..dh {
            let sy = y * sh / dh;
            for x in 0..dw {
                let sx = x * sw / dw;
                dst[y * dw + x] = src[sy * sw + sx];
            }
        }
    }
}

#[derive(Copy, Clone)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,   // radians (Q12 yaw converted)
    pub pitch: f32, // radians, positive looks up
    pub roll: f32,
}

impl Camera {
    pub fn from_player(p: &crate::save::Player) -> Self {
        let yaw = (p.yaw as f32) * std::f32::consts::TAU / 4096.0;
        let pitch = (p.pitch as f32) * std::f32::consts::TAU / 4096.0;
        let eye = p.y + crate::EYE_HEIGHT - if p.sneaking { 8 } else { 0 };
        Self {
            x: p.x as f32 / BLOCK as f32,
            y: eye as f32 / BLOCK as f32,
            z: p.z as f32 / BLOCK as f32,
            yaw,
            pitch,
            roll: 0.0,
        }
    }

    /// Look direction in world block units (same convention as gte_load_camera:
    /// yaw 0 looks +Z, pitch > 0 looks up).
    pub fn forward(&self) -> (f32, f32, f32) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        (cp * sy, sp, cp * cy)
    }
    pub fn basis(&self) -> [(f32, f32, f32); 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        // right, up-screen (world vector mapping to negative screen y), forward
        let right = (cy, 0.0, -sy);
        let up = (sp * sy, -cp, sp * cy);
        let fwd = (cp * sy, sp, cp * cy);
        [right, up, fwd]
    }
}

pub struct FrameLight {
    pub daylight: f32,
    pub sky_horizon: (f32, f32, f32),
    pub sky_zenith: (f32, f32, f32),
    pub fog: (f32, f32, f32),
}

pub fn sky_light(day: u32) -> FrameLight {
    let frac = (day % crate::DAY_LEN) as f32 / crate::DAY_LEN as f32;
    let theta = frac * std::f32::consts::TAU;
    let sun = theta.sin();
    let day_f = ((sun + 0.5) / 0.9).clamp(0.0, 1.0);
    let daylight = 0.22 + 0.78 * (day_f * day_f * (3.0 - 2.0 * day_f));
    let night_h = (12.0, 18.0, 58.0);
    let day_h = (120.0, 167.0, 255.0);
    let night_z = (4.0, 6.0, 28.0);
    let day_z = (58.0, 110.0, 214.0);
    let lerp = |a: (f32, f32, f32), b: (f32, f32, f32), t: f32| {
        (
            a.0 + (b.0 - a.0) * t,
            a.1 + (b.1 - a.1) * t,
            a.2 + (b.2 - a.2) * t,
        )
    };
    // A warm sunset tint around dawn/dusk.
    let horizon = lerp(night_h, day_h, day_f);
    let zenith = lerp(night_z, day_z, day_f);
    FrameLight {
        daylight,
        sky_horizon: horizon,
        sky_zenith: zenith,
        fog: horizon,
    }
}

/// Sky and terrain lighting with weather darkening and lightning flash.
pub fn sky_light_weather(day: u32, rain: i32, thunder: i32, flash: i32) -> FrameLight {
    let mut fl = sky_light(day);
    let r = (rain.clamp(0, 255) as f32) / 255.0;
    let th = (thunder.clamp(0, 255) as f32) / 255.0;
    let dark = 1.0 - r * (5.0 / 16.0) - th * (5.0 / 16.0);
    fl.daylight = (fl.daylight * dark).max(0.18);
    let over = (fl.sky_horizon.0 * 0.72, fl.sky_horizon.1 * 0.74, fl.sky_horizon.2 * 0.78);
    let mix = |a: (f32, f32, f32), b: (f32, f32, f32), t: f32| {
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
    };
    fl.sky_horizon = mix(fl.sky_horizon, over, r);
    fl.sky_zenith = mix(fl.sky_zenith, over, r);
    if th > 0.0 {
        let g = (fl.sky_zenith.0 + fl.sky_zenith.1 + fl.sky_zenith.2) / 3.0 * 0.5;
        let grey = (g, g, g * 1.05);
        fl.sky_horizon = mix(fl.sky_horizon, grey, th * 0.75);
        fl.sky_zenith = mix(fl.sky_zenith, grey, th * 0.75);
    }
    if flash > 0 {
        let t = (flash.clamp(0, 255) as f32) / 255.0 * 0.45;
        fl.sky_horizon = mix(fl.sky_horizon, (204.0, 204.0, 255.0), t);
        fl.sky_zenith = mix(fl.sky_zenith, (204.0, 204.0, 255.0), t);
        fl.daylight = (fl.daylight + (1.0 - fl.daylight) * t).min(1.0);
    }
    fl.fog = fl.sky_horizon;
    fl
}

struct RasterVert {
    x: f32,
    y: f32,
    iz: f32,
    u: f32,
    v: f32,
}

#[derive(Copy, Clone)]
struct CamVert {
    x: f32,
    y: f32,
    z: f32,
    u: f32,
    v: f32,
}

impl Fb {
    fn project_poly(
        &mut self,
        cache: &TileCache,
        tile: u8,
        verts: &[CamVert],
        shade: f32,
        alpha: f32,
        fog_t: f32,
        fog: (f32, f32, f32),
    ) {
        // Clip against the near plane z >= 0.05.
        const NEAR: f32 = 0.05;
        let mut poly: Vec<CamVert> = Vec::with_capacity(6);
        for i in 0..verts.len() {
            let a = &verts[i];
            let b = &verts[(i + 1) % verts.len()];
            let ain = a.z >= NEAR;
            let bin = b.z >= NEAR;
            if ain {
                poly.push(CamVert {
                    x: a.x,
                    y: a.y,
                    z: a.z,
                    u: a.u,
                    v: a.v,
                });
            }
            if ain != bin {
                let t = (NEAR - a.z) / (b.z - a.z);
                poly.push(CamVert {
                    x: a.x + (b.x - a.x) * t,
                    y: a.y + (b.y - a.y) * t,
                    z: NEAR,
                    u: a.u + (b.u - a.u) * t,
                    v: a.v + (b.v - a.v) * t,
                });
            }
        }
        if poly.len() < 3 {
            return;
        }
        let sv: Vec<RasterVert> = poly
            .iter()
            .map(|p| {
                let iz = 1.0 / p.z;
                RasterVert {
                    x: 160.0 + p.x * FOCAL * iz,
                    y: 120.0 + p.y * FOCAL * iz,
                    iz,
                    u: p.u,
                    v: p.v,
                }
            })
            .collect();
        for i in 1..sv.len() - 1 {
            self.raster_tri(cache, tile, &sv[0], &sv[i], &sv[i + 1], shade, alpha, fog_t, fog);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn raster_tri(
        &mut self,
        cache: &TileCache,
        tile: u8,
        a: &RasterVert,
        b: &RasterVert,
        c: &RasterVert,
        shade: f32,
        alpha: f32,
        fog_t: f32,
        fog: (f32, f32, f32),
    ) {
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1e-4 {
            return;
        }
        let minx = a.x.min(b.x).min(c.x).floor().max(0.0) as i32;
        let maxx = a.x.max(b.x).max(c.x).ceil().min(self.w as f32 - 1.0) as i32;
        let miny = a.y.min(b.y).min(c.y).floor().max(0.0) as i32;
        let maxy = a.y.max(b.y).max(c.y).ceil().min(self.h as f32 - 1.0) as i32;
        if minx > maxx || miny > maxy {
            return;
        }
        let inv_area = 1.0 / area;
        let t = (tile as usize).min(cache.px.len() - 1);
        let tilepx = &cache.px[t];
        let tilealpha = &cache.alpha[t];
        let fogr = fog.0;
        let fogg = fog.1;
        let fogb = fog.2;
        for py in miny..=maxy {
            let fy = py as f32 + 0.5;
            for px in minx..=maxx {
                let fx = px as f32 + 0.5;
                let w0 = ((b.x - fx) * (c.y - fy) - (b.y - fy) * (c.x - fx)) * inv_area;
                let w1 = ((c.x - fx) * (a.y - fy) - (c.y - fy) * (a.x - fx)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let iz = w0 * a.iz + w1 * b.iz + w2 * c.iz;
                let idx = py as usize * self.w + px as usize;
                if iz <= self.z[idx] {
                    continue;
                }
                let u = (w0 * a.u * a.iz + w1 * b.u * b.iz + w2 * c.u * c.iz) / iz;
                let v = (w0 * a.v * a.iz + w1 * b.v * b.iz + w2 * c.v * c.iz) / iz;
                let tx = (u as i32).clamp(0, 15) as usize;
                let ty = (v as i32).clamp(0, 15) as usize;
                let ti = ty * 16 + tx;
                if !tilealpha[ti] {
                    continue;
                }
                let src = tilepx[ti];
                let mut r = red(src) as f32 * shade;
                let mut g = green(src) as f32 * shade;
                let mut b = blue(src) as f32 * shade;
                if fog_t > 0.0 {
                    r += (fogr - r) * fog_t;
                    g += (fogg - g) * fog_t;
                    b += (fogb - b) * fog_t;
                }
                let r = r.clamp(0.0, 255.0) as u8;
                let g = g.clamp(0.0, 255.0) as u8;
                let b = b.clamp(0.0, 255.0) as u8;
                if alpha >= 0.999 {
                    self.px[idx] = rgb(r, g, b);
                    if alpha > 0.8 {
                        self.z[idx] = iz;
                    }
                } else {
                    // Blend with the existing scene colour; don't occlude.
                    let d = self.px[idx];
                    let rr = (red(d) as f32 * (1.0 - alpha) + r as f32 * alpha) as u8;
                    let gg = (green(d) as f32 * (1.0 - alpha) + g as f32 * alpha) as u8;
                    let bb = (blue(d) as f32 * (1.0 - alpha) + b as f32 * alpha) as u8;
                    self.px[idx] = rgb(rr, gg, bb);
                }
            }
        }
    }

    fn emit_quad(
        &mut self,
        cache: &TileCache,
        tile: u8,
        corners: [(f32, f32, f32); 4],
        uvs: [(f32, f32); 4],
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        face_center: (f32, f32, f32),
        normal: (f32, f32, f32),
        lights: &[(f32, f32, f32, u8)],
        sky_dark: f32,
        shade_base: f32,
        alpha: f32,
        fl: &FrameLight,
    ) {
        // Backface check: skip faces pointing away from camera.
        let to_cam = (
            cam.x - face_center.0,
            cam.y - face_center.1,
            cam.z - face_center.2,
        );
        if to_cam.0 * normal.0 + to_cam.1 * normal.1 + to_cam.2 * normal.2 <= -0.001 {
            return;
        }
        let dist = (to_cam.0 * to_cam.0 + to_cam.1 * to_cam.1 + to_cam.2 * to_cam.2).sqrt();
        // Sky light and block light.
        let sky = fl.daylight * sky_dark;
        let mut torch = 0.0f32;
        for &(lx, ly, lz, tier) in lights {
            let d = (face_center.0 - lx).abs() + (face_center.1 - ly).abs() + (face_center.2 - lz).abs();
            let reach = match tier {
                1 => 3.0,
                2 => 6.0,
                _ => 9.0,
            };
            if d < reach {
                torch = torch.max(1.0 - d / reach * 0.6);
            }
        }
        let light = sky.max(torch).clamp(0.16, 1.0);
        let shade = (shade_base * light * 1.05).min(1.0);
        let fog_t = ((dist - 10.0) / 18.0).clamp(0.0, 0.92);
        let mut cv = [CamVert {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            u: 0.0,
            v: 0.0,
        }; 4];
        for i in 0..4 {
            let dx = corners[i].0 - cam.x;
            let dy = corners[i].1 - cam.y;
            let dz = corners[i].2 - cam.z;
            let cx = dx * basis[0].0 + dy * basis[0].1 + dz * basis[0].2;
            let cy = dx * basis[1].0 + dy * basis[1].1 + dz * basis[1].2;
            let cz = dx * basis[2].0 + dy * basis[2].1 + dz * basis[2].2;
            cv[i] = CamVert {
                x: cx,
                y: cy,
                z: cz,
                u: uvs[i].0,
                v: uvs[i].1,
            };
        }
        self.project_poly(cache, tile, &cv, shade, alpha, fog_t, fl.fog);
    }

    #[allow(clippy::too_many_arguments)]
    /// Camera-facing textured sprite quad (dropped items), lit and fogged like
    /// a world face. Corners/uvs are in world block units / tile-local 0..16.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_sprite_quad(
        &mut self,
        cache: &TileCache,
        tile: u8,
        corners: [(f32, f32, f32); 4],
        uvs: [(f32, f32); 4],
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        center: (f32, f32, f32),
        normal: (f32, f32, f32),
        lights: &[(f32, f32, f32, u8)],
        fl: &FrameLight,
        shade: f32,
    ) {
        self.emit_quad(
            cache, tile, corners, uvs, cam, basis, center, normal, lights, 1.0, shade, 1.0, fl,
        );
    }

    /// Arbitrary world-space textured quad on an axis-aligned mob face.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_tile_quad(
        &mut self,
        cache: &TileCache,
        tile: u8,
        corners: [(f32, f32, f32); 4],
        uvs: [(f32, f32); 4],
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        center: (f32, f32, f32),
        normal: (f32, f32, f32),
        fl: &FrameLight,
        shade: f32,
    ) {
        self.emit_quad(
            cache, tile, corners, uvs, cam, basis, center, normal, &[], 1.0, shade, 1.0, fl,
        );
    }

    fn emit_box(
        &mut self,
        cache: &TileCache,
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        bx: i32,
        by: i32,
        bz: i32,
        x0: f32,
        y0: f32,
        z0: f32,
        x1: f32,
        y1: f32,
        z1: f32,
        tiles: &[u8; 6],
        lights: &[(f32, f32, f32, u8)],
        sky_dark: f32,
        alpha: f32,
        fl: &FrameLight,
        full_shade: Option<f32>,
    ) {
        let (ox, oy, oz) = (bx as f32, by as f32, bz as f32);
        let ax = ox + x0;
        let ay = oy + y0;
        let az = oz + z0;
        let bx1 = ox + x1;
        let by1 = oy + y1;
        let bz1 = oz + z1;
        let cx = (ax + bx1) * 0.5;
        let cy = (ay + by1) * 0.5;
        let cz = (az + bz1) * 0.5;
        let corners: [[(f32, f32, f32); 4]; 6] = [
            // +X
            [
                (bx1, by1, bz1),
                (bx1, by1, az),
                (bx1, ay, az),
                (bx1, ay, bz1),
            ],
            // -X
            [
                (ax, by1, az),
                (ax, by1, bz1),
                (ax, ay, bz1),
                (ax, ay, az),
            ],
            // +Y
            [
                (ax, by1, az),
                (bx1, by1, az),
                (bx1, by1, bz1),
                (ax, by1, bz1),
            ],
            // -Y
            [
                (ax, ay, bz1),
                (bx1, ay, bz1),
                (bx1, ay, az),
                (ax, ay, az),
            ],
            // +Z
            [
                (ax, by1, bz1),
                (bx1, by1, bz1),
                (bx1, ay, bz1),
                (ax, ay, bz1),
            ],
            // -Z
            [
                (bx1, by1, az),
                (ax, by1, az),
                (ax, ay, az),
                (bx1, ay, az),
            ],
        ];
        // UVs from cell coordinates (in 1/16 block units, 0..16 = one tile).
        let sx = (bx1 - ax) * 16.0;
        let sy = (by1 - ay) * 16.0;
        let sz = (bz1 - az) * 16.0;
        let ux0 = x0 * 16.0;
        let ux1 = x1 * 16.0;
        let uy0 = y0 * 16.0;
        let uy1 = y1 * 16.0;
        let uz0 = z0 * 16.0;
        let uz1 = z1 * 16.0;
        let uvs_list: [[(f32, f32); 4]; 6] = [
            // +X: u along -z, v from top to bottom
            [(uz1, uy0), (uz0, uy0), (uz0, uy1), (uz1, uy1)],
            // -X
            [(uz0, uy0), (uz1, uy0), (uz1, uy1), (uz0, uy1)],
            // +Y: u=x, v=z
            [(ux0, uz0), (ux1, uz0), (ux1, uz1), (ux0, uz1)],
            // -Y
            [(ux0, uz1), (ux1, uz1), (ux1, uz0), (ux0, uz0)],
            // +Z
            [(ux0, uy0), (ux1, uy0), (ux1, uy1), (ux0, uy1)],
            // -Z
            [(ux1, uy0), (ux0, uy0), (ux0, uy1), (ux1, uy1)],
        ];
        let normals = [
            (1.0, 0.0, 0.0),
            (-1.0, 0.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, -1.0, 0.0),
            (0.0, 0.0, 1.0),
            (0.0, 0.0, -1.0),
        ];
        let _ = (sx, sy, sz);
        for d in 0..6 {
            let tile = tiles[d];
            if tile == shape::NO_TILE {
                continue;
            }
            let fc = match d {
                0 => (bx1, cy, cz),
                1 => (ax, cy, cz),
                2 => (cx, by1, cz),
                3 => (cx, ay, cz),
                4 => (cx, cy, bz1),
                _ => (cx, cy, az),
            };
            let shade_base = full_shade.unwrap_or(blocks::face_shade(d) as f32 / 128.0);
            self.emit_quad(
                cache,
                tile,
                corners[d],
                uvs_list[d],
                cam,
                basis,
                fc,
                normals[d],
                lights,
                sky_dark,
                shade_base,
                alpha,
                fl,
            );
        }
    }

    fn raster_tri_solid(
        &mut self,
        a: (f32, f32, f32),
        b: (f32, f32, f32),
        c: (f32, f32, f32),
        col: (u8, u8, u8),
        shade: f32,
        alpha: f32,
        fog_t: f32,
        fog: (f32, f32, f32),
    ) {
        let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        if area.abs() < 1e-4 {
            return;
        }
        let minx = a.0.min(b.0).min(c.0).floor().max(0.0) as i32;
        let maxx = a.0.max(b.0).max(c.0).ceil().min(self.w as f32 - 1.0) as i32;
        let miny = a.1.min(b.1).min(c.1).floor().max(0.0) as i32;
        let maxy = a.1.max(b.1).max(c.1).ceil().min(self.h as f32 - 1.0) as i32;
        if minx > maxx || miny > maxy {
            return;
        }
        let inv_area = 1.0 / area;
        let mut r = col.0 as f32 * shade;
        let mut g = col.1 as f32 * shade;
        let mut bcol = col.2 as f32 * shade;
        if fog_t > 0.0 {
            r += (fog.0 - r) * fog_t;
            g += (fog.1 - g) * fog_t;
            bcol += (fog.2 - bcol) * fog_t;
        }
        let r = r.clamp(0.0, 255.0) as u8;
        let g = g.clamp(0.0, 255.0) as u8;
        let bcol = bcol.clamp(0.0, 255.0) as u8;
        for py in miny..=maxy {
            let fy = py as f32 + 0.5;
            for px in minx..=maxx {
                let fx = px as f32 + 0.5;
                let w0 = ((b.0 - fx) * (c.1 - fy) - (b.1 - fy) * (c.0 - fx)) * inv_area;
                let w1 = ((c.0 - fx) * (a.1 - fy) - (c.1 - fy) * (a.0 - fx)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let iz = w0 * a.2 + w1 * b.2 + w2 * c.2;
                let idx = py as usize * self.w + px as usize;
                if iz <= self.z[idx] {
                    continue;
                }
                if alpha >= 0.999 {
                    self.px[idx] = rgb(r, g, bcol);
                    self.z[idx] = iz;
                } else {
                    let d = self.px[idx];
                    let rr = (red(d) as f32 * (1.0 - alpha) + r as f32 * alpha) as u8;
                    let gg = (green(d) as f32 * (1.0 - alpha) + g as f32 * alpha) as u8;
                    let bb = (blue(d) as f32 * (1.0 - alpha) + bcol as f32 * alpha) as u8;
                    self.px[idx] = rgb(rr, gg, bb);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_solid_quad(
        &mut self,
        corners: [(f32, f32, f32); 4],
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        col: (u8, u8, u8),
        shade: f32,
        alpha: f32,
        fog: (f32, f32, f32),
        fog_start: f32,
    ) {
        let mut cv = [(0.0f32, 0.0f32, 0.0f32); 4];
        for i in 0..4 {
            let dx = corners[i].0 - cam.x;
            let dy = corners[i].1 - cam.y;
            let dz = corners[i].2 - cam.z;
            cv[i] = (
                dx * basis[0].0 + dy * basis[0].1 + dz * basis[0].2,
                dx * basis[1].0 + dy * basis[1].1 + dz * basis[1].2,
                dx * basis[2].0 + dy * basis[2].1 + dz * basis[2].2,
            );
        }
        let mut poly: Vec<(f32, f32, f32)> = Vec::with_capacity(6);
        const NEAR: f32 = 0.05;
        for i in 0..4 {
            let a = cv[i];
            let b = cv[(i + 1) & 3];
            let ain = a.2 >= NEAR;
            let bin = b.2 >= NEAR;
            if ain {
                poly.push(a);
            }
            if ain != bin {
                let t = (NEAR - a.2) / (b.2 - a.2);
                poly.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, NEAR));
            }
        }
        if poly.len() < 3 {
            return;
        }
        let sv: Vec<(f32, f32, f32)> = poly
            .iter()
            .map(|p| {
                let iz = 1.0 / p.2;
                (160.0 + p.0 * FOCAL * iz, 120.0 + p.1 * FOCAL * iz, iz)
            })
            .collect();
        let dist = ((cv[0].0 * cv[0].0 + cv[0].1 * cv[0].1 + cv[0].2 * cv[0].2).sqrt()).max(0.01);
        let fog_t = ((dist - fog_start) / 24.0).clamp(0.0, 0.92);
        for i in 1..sv.len() - 1 {
            self.raster_tri_solid(sv[0], sv[i], sv[i + 1], col, shade, alpha, fog_t, fog);
        }
    }

    pub fn emit_solid_box(
        &mut self,
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        min: (f32, f32, f32),
        max: (f32, f32, f32),
        col: (u8, u8, u8),
        alpha: f32,
        fl: &FrameLight,
        hurt_flash: bool,
    ) {
        let (ax, ay, az) = min;
        let (bx, by, bz) = max;
        let faces: [[(f32, f32, f32); 4]; 6] = [
            [(bx, by, bz), (bx, by, az), (bx, ay, az), (bx, ay, bz)], // +X
            [(ax, by, az), (ax, by, bz), (ax, ay, bz), (ax, ay, az)], // -X
            [(ax, by, az), (bx, by, az), (bx, by, bz), (ax, by, bz)], // +Y
            [(ax, ay, bz), (bx, ay, bz), (bx, ay, az), (ax, ay, az)], // -Y
            [(ax, by, bz), (bx, by, bz), (bx, ay, bz), (ax, ay, bz)], // +Z
            [(bx, by, az), (ax, by, az), (ax, ay, az), (bx, ay, az)], // -Z
        ];
        let shades = [0.82, 0.55, 1.0, 0.42, 0.68, 0.46];
        let light = fl.daylight.max(0.28);
        let base = if hurt_flash { (230, 50, 50) } else { col };
        for d in 0..6 {
            let shade = shades[d] * light;
            self.emit_solid_quad(faces[d], cam, basis, base, shade, alpha, fl.fog, 10.0);
        }
    }

    /// Textured world-space box wearing the shared mob hide tile through the
    /// kind's face palette (PS1 emit_body_box parity).
    #[allow(clippy::too_many_arguments)]
    pub fn emit_hide_box(
        &mut self,
        cache: &TileCache,
        cam: &Camera,
        basis: &[(f32, f32, f32); 3],
        min: (f32, f32, f32),
        max: (f32, f32, f32),
        face_tile: u8,
        fl: &FrameLight,
    ) {
        let (ax, ay, az) = min;
        let (bx, by, bz) = max;
        let faces: [[(f32, f32, f32); 4]; 6] = [
            [(bx, by, bz), (bx, by, az), (bx, ay, az), (bx, ay, bz)],
            [(ax, by, az), (ax, by, bz), (ax, ay, bz), (ax, ay, az)],
            [(ax, by, az), (bx, by, az), (bx, by, bz), (ax, by, bz)],
            [(ax, ay, bz), (bx, ay, bz), (bx, ay, az), (ax, ay, az)],
            [(ax, by, bz), (bx, by, bz), (bx, ay, bz), (ax, ay, bz)],
            [(bx, by, az), (ax, by, az), (ax, ay, az), (bx, ay, az)],
        ];
        let uvs: [[(f32, f32); 4]; 6] = [
            [(16.0, 0.0), (0.0, 0.0), (0.0, 16.0), (16.0, 16.0)],
            [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)],
            [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)],
            [(0.0, 16.0), (16.0, 16.0), (16.0, 0.0), (0.0, 0.0)],
            [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)],
            [(16.0, 0.0), (0.0, 0.0), (0.0, 16.0), (16.0, 16.0)],
        ];
        let normals = [
            (1.0, 0.0, 0.0),
            (-1.0, 0.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, -1.0, 0.0),
            (0.0, 0.0, 1.0),
            (0.0, 0.0, -1.0),
        ];
        let shades = [0.82f32, 0.55, 1.0, 0.42, 0.68, 0.46];
        let tile = TileCache::hide_tile(face_tile);
        let cx = (ax + bx) * 0.5;
        let cy = (ay + by) * 0.5;
        let cz = (az + bz) * 0.5;
        for d in 0..6 {
            let fc = match d {
                0 => (bx, cy, cz),
                1 => (ax, cy, cz),
                2 => (cx, by, cz),
                3 => (cx, ay, cz),
                4 => (cx, cy, bz),
                _ => (cx, cy, az),
            };
            self.emit_quad(
                cache, tile, faces[d], uvs[d], cam, basis, fc, normals[d], &[], 1.0, shades[d], 1.0, fl,
            );
        }
    }
}


/// Draw boats and minecarts in the current dimension (PS1 vehicle::render box
/// proportions, using the PC solid-box path).
pub fn render_vehicles(
    fb: &mut Fb,
    cam: &Camera,
    day: u32,
    vehicles: &[crate::vehicle::Vehicle],
    dim: u8,
) {
    let basis = cam.basis();
    let fl = sky_light(day);
    for v in vehicles {
        if v.dim != dim {
            continue;
        }
        let x = v.x as f32 / BLOCK as f32;
        let y = v.y as f32 / BLOCK as f32;
        let z = v.z as f32 / BLOCK as f32;
        if (x - cam.x).abs() + (z - cam.z).abs() > 40.0 || (y - cam.y).abs() > 24.0 {
            continue;
        }
        if v.kind == crate::vehicle::KIND_BOAT {
            let wood = (150, 105, 62);
            let dark = (105, 72, 42);
            let along_x = (v.yaw as f32 * std::f32::consts::TAU / 4096.0).sin().abs()
                >= (v.yaw as f32 * std::f32::consts::TAU / 4096.0).cos().abs();
            if along_x {
                fb.emit_solid_box(cam, &basis, (x - 0.5, y + 0.03, z - 0.31), (x + 0.5, y + 0.22, z + 0.31), wood, 1.0, &fl, false);
                fb.emit_solid_box(cam, &basis, (x - 0.375, y + 0.16, z - 0.22), (x + 0.375, y + 0.25, z + 0.22), dark, 1.0, &fl, false);
            } else {
                fb.emit_solid_box(cam, &basis, (x - 0.31, y + 0.03, z - 0.5), (x + 0.31, y + 0.22, z + 0.5), wood, 1.0, &fl, false);
                fb.emit_solid_box(cam, &basis, (x - 0.22, y + 0.16, z - 0.375), (x + 0.22, y + 0.25, z + 0.375), dark, 1.0, &fl, false);
            }
        } else {
            let iron = (156, 160, 168);
            let dark = (78, 82, 90);
            fb.emit_solid_box(cam, &basis, (x - 0.34, y + 0.06, z - 0.34), (x + 0.34, y + 0.31, z + 0.34), iron, 1.0, &fl, false);
            fb.emit_solid_box(cam, &basis, (x - 0.23, y + 0.22, z - 0.23), (x + 0.23, y + 0.31, z + 0.23), dark, 1.0, &fl, false);
            for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let cx = x + sx * 0.30;
                let cz = z + sz * 0.27;
                fb.emit_solid_box(cam, &basis, (cx - 0.09, y, cz - 0.09), (cx + 0.09, y + 0.11, cz + 0.09), dark, 1.0, &fl, false);
            }
        }
    }
}

pub fn render_entities(
    fb: &mut Fb,
    cache: &TileCache,
    world: &World,
    cam: &Camera,
    day: u32,
    sim: &crate::sim::Sim,
) {
    let basis = cam.basis();
    let fl = sky_light(day);

    // Mobs: species-specific box silhouettes (bipeds, quadrupeds, chickens,
    // spiders, flyers, dragon) matching the PS1 models' proportions and gait.
    for i in 0..crate::mob::CAP {
        let m = crate::mob::get(i);
        if !m.alive {
            continue;
        }
        let (hw, h) = crate::mob::dims(m.kind);
        let hw = hw as f32 / BLOCK as f32;
        let h = h as f32 / BLOCK as f32;
        let x = m.x as f32 / BLOCK as f32;
        let y = m.y as f32 / BLOCK as f32;
        let z = m.z as f32 / BLOCK as f32;
        if (x - cam.x).abs() + (z - cam.z).abs() > 36.0 || (y - cam.y).abs() > 24.0 {
            continue;
        }
        let base = if m.priming {
            (250, 250, 250)
        } else if m.charged {
            (110, 190, 255)
        } else if m.hurt {
            let c = mob_color(m.kind);
            ((c.0 / 2).saturating_add(128), c.1 / 2, c.2 / 2)
        } else {
            mob_color(m.kind)
        };
        let legc = mob_scale(base, 72, 100);
        draw_mob_model(fb, cache, cam, &basis, &fl, m, hw, h, base, legc, m.hurt);
    }

    // Arrows (thin dark boxes along the flight direction).
    for i in 0..crate::mob::arrow_cap() {
        let (alive, ax, ay, az) = crate::mob::arrow_view(i);
        if !alive {
            continue;
        }
        let (vx, vy, vz) = crate::mob::arrow_vel(i);
        let x = ax as f32 / BLOCK as f32;
        let y = ay as f32 / BLOCK as f32;
        let z = az as f32 / BLOCK as f32;
        let lx = vx as f32 / 256.0 / BLOCK as f32 * 0.5;
        let ly = vy as f32 / 256.0 / BLOCK as f32 * 0.5;
        let lz = vz as f32 / 256.0 / BLOCK as f32 * 0.5;
        let min = ((x + lx).min(x - lx) - 0.03, (y + ly).min(y - ly) - 0.03, (z + lz).min(z - lz) - 0.03);
        let max = ((x + lx).max(x - lx) + 0.03, (y + ly).max(y - ly) + 0.03, (z + lz).max(z - lz) + 0.03);
        fb.emit_solid_box(cam, &basis, min, max, (60, 52, 40), 1.0, &fl, false);
    }

    // Primed TNT.
    for tv in crate::tnt::views() {
        let x = tv.x as f32 / BLOCK as f32;
        let y = tv.y as f32 / BLOCK as f32;
        let z = tv.z as f32 / BLOCK as f32;
        let col = if tv.flash { (255, 255, 255) } else { (196, 44, 32) };
        fb.emit_solid_box(
            cam,
            &basis,
            (x - 0.48, y, z - 0.48),
            (x + 0.48, y + 0.96, z + 0.48),
            col,
            1.0,
            &fl,
            false,
        );
        if !tv.flash {
            fb.emit_solid_box(
                cam,
                &basis,
                (x - 0.49, y + 0.34, z - 0.49),
                (x + 0.49, y + 0.62, z + 0.49),
                (226, 224, 214),
                1.0,
                &fl,
                false,
            );
        }
    }

    // Dropped items: camera-facing textured sprite quads that bob and spin
    // like PS1's render_drops, instead of flat-coloured cubes.
    for d in &sim.drops {
        let (x, y, z) = d.render_pos();
        let tile = blocks::icon_tile(d.item);
        let bob = ((d.age as f32) * 0.08).sin() * 0.045;
        let spin = ((d.age as f32) * 0.16).sin().abs();
        let half_w = 0.075 + 0.135 * spin;
        let half_h = 0.21;
        let (rx, ry, rz) = basis[0];
        let (ux, uy, uz) = basis[1];
        let center = (x, y + 0.02 + bob, z);
        let tl = (center.0 - rx * half_w + ux * half_h, center.1 - ry * half_w + uy * half_h, center.2 - rz * half_w + uz * half_h);
        let tr = (center.0 + rx * half_w + ux * half_h, center.1 + ry * half_w + uy * half_h, center.2 + rz * half_w + uz * half_h);
        let br = (center.0 + rx * half_w - ux * half_h, center.1 + ry * half_w - uy * half_h, center.2 + rz * half_w - uz * half_h);
        let bl = (center.0 - rx * half_w - ux * half_h, center.1 - ry * half_w - uy * half_h, center.2 - rz * half_w - uz * half_h);
        let normal = (-basis[2].0, -basis[2].1, -basis[2].2);
        fb.emit_sprite_quad(
            cache,
            tile,
            [tl, tr, br, bl],
            [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)],
            cam,
            &basis,
            center,
            normal,
            &[],
            &fl,
            0.95,
        );
    }

    // Particle dots.
    for p in &sim.particles {
        let dx = p.x - cam.x;
        let dy = p.y - cam.y;
        let dz = p.z - cam.z;
        let cx = dx * basis[0].0 + dy * basis[0].1 + dz * basis[0].2;
        let cy = dx * basis[1].0 + dy * basis[1].1 + dz * basis[1].2;
        let cz = dx * basis[2].0 + dy * basis[2].1 + dz * basis[2].2;
        if cz <= 0.05 {
            continue;
        }
        let iz = 1.0 / cz;
        let sx = (160.0 + cx * FOCAL * iz) as i32;
        let sy = (120.0 + cy * FOCAL * iz) as i32;
        if sx < 0 || sy < 0 || sx as usize >= fb.w || sy as usize >= fb.h {
            continue;
        }
        let idx = sy as usize * fb.w + sx as usize;
        if iz > fb.z[idx] {
            let col = rgb(p.col.0, p.col.1, p.col.2);
            fb.px[idx] = col;
            if p.life > 6 {
                for (ox, oy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let xx = sx + ox;
                    let yy = sy + oy;
                    if xx >= 0 && yy >= 0 && (xx as usize) < fb.w && (yy as usize) < fb.h {
                        fb.px[yy as usize * fb.w + xx as usize] = col;
                    }
                }
            }
        }
    }
}

fn mob_scale(c: (u8, u8, u8), num: u32, den: u32) -> (u8, u8, u8) {
    (
        (c.0 as u32 * num / den).min(255) as u8,
        (c.1 as u32 * num / den).min(255) as u8,
        (c.2 as u32 * num / den).min(255) as u8,
    )
}

fn mob_gait(walk: u8, amp: f32, antiphase: bool) -> f32 {
    let phase = walk as f32 * std::f32::consts::TAU / 256.0
        + if antiphase { std::f32::consts::PI } else { 0.0 };
    phase.sin() * amp
}

fn mob_facing_axis(facing: u8) -> (f32, f32) {
    match facing {
        0 => (0.0, 1.0),
        1 => (1.0, 0.0),
        2 => (0.0, -1.0),
        _ => (-1.0, 0.0),
    }
}

#[allow(clippy::too_many_arguments)]
fn mob_box(
    fb: &mut Fb,
    cam: &Camera,
    basis: &[(f32, f32, f32); 3],
    fl: &FrameLight,
    x0: f32,
    y0: f32,
    z0: f32,
    x1: f32,
    y1: f32,
    z1: f32,
    col: (u8, u8, u8),
    alpha: f32,
    hurt: bool,
) {
    fb.emit_solid_box(cam, basis, (x0, y0, z0), (x1, y1, z1), col, alpha, fl, hurt);
}

#[allow(clippy::too_many_arguments)]
fn mob_hide_box(
    fb: &mut Fb,
    cache: &TileCache,
    cam: &Camera,
    basis: &[(f32, f32, f32); 3],
    fl: &FrameLight,
    x0: f32,
    y0: f32,
    z0: f32,
    x1: f32,
    y1: f32,
    z1: f32,
    base: (u8, u8, u8),
    face_tile: u8,
    flash: bool,
) {
    if flash {
        fb.emit_solid_box(cam, basis, (x0, y0, z0), (x1, y1, z1), base, 1.0, fl, true);
    } else {
        fb.emit_hide_box(cache, cam, basis, (x0, y0, z0), (x1, y1, z1), face_tile, fl);
    }
}

fn draw_dragon_model(
    fb: &mut Fb,
    cam: &Camera,
    basis: &[(f32, f32, f32); 3],
    fl: &FrameLight,
    x: f32,
    y: f32,
    z: f32,
    hw: f32,
    h: f32,
) {
    let body = (34, 26, 44);
    let dark = (22, 16, 30);
    let wing = (30, 22, 40);
    mob_box(fb, cam, basis, fl, x - hw / 2.0, y, z - hw, x + hw / 2.0, y + h * 2.0 / 3.0, z + hw / 2.0, body, 1.0, false);
    mob_box(fb, cam, basis, fl, x - hw / 4.0, y + h / 6.0, z + hw / 2.0, x + hw / 4.0, y + h / 2.0, z + hw * 1.5, dark, 1.0, false);
    mob_box(fb, cam, basis, fl, x - hw / 3.0, y + h / 3.0, z - hw * 1.5, x + hw / 3.0, y + h, z - hw, body, 1.0, false);
    mob_box(fb, cam, basis, fl, x - hw / 5.0, y + h / 3.0, z - hw * 2.0, x + hw / 5.0, y + h * 2.0 / 3.0, z - hw * 1.5, dark, 1.0, false);
    mob_box(fb, cam, basis, fl, x - hw * 2.0, y + h / 2.0, z - hw / 2.0, x - hw / 2.0, y + h * 2.0 / 3.0, z + hw / 2.0, wing, 1.0, false);
    mob_box(fb, cam, basis, fl, x + hw / 2.0, y + h / 2.0, z - hw / 2.0, x + hw * 2.0, y + h * 2.0 / 3.0, z + hw / 2.0, wing, 1.0, false);
    mob_box(fb, cam, basis, fl, x - hw / 4.0, y + h * 3.0 / 4.0, z - hw * 1.5 - 0.06, x - hw / 8.0, y + h * 7.0 / 8.0, z - hw * 1.5, (200, 90, 240), 1.0, false);
    mob_box(fb, cam, basis, fl, x + hw / 8.0, y + h * 3.0 / 4.0, z - hw * 1.5 - 0.06, x + hw / 4.0, y + h * 7.0 / 8.0, z - hw * 1.5, (200, 90, 240), 1.0, false);
}

#[allow(clippy::too_many_arguments)]

fn mob_face_tile(kind: u8) -> u8 {
    use crate::mob;
    match kind {
        mob::PIG => tex::T_FACE_PIG,
        mob::COW => tex::T_FACE_COW,
        mob::SHEEP => tex::T_FACE_SHEEP,
        mob::CHICKEN => tex::T_FACE_CHICKEN,
        mob::ZOMBIE => tex::T_FACE_ZOMBIE,
        mob::SKELETON => tex::T_FACE_SKELETON,
        mob::SAPPER => tex::T_FACE_SAPPER,
        mob::WRAITH => tex::T_FACE_WRAITH,
        mob::EMBER => tex::T_FACE_EMBER,
        mob::WAILER => tex::T_FACE_WAILER,
        mob::CHARRED_SK => tex::T_FACE_CHARRED,
        mob::VILLAGER => tex::T_FACE_VILLAGER,
        mob::WOLF => tex::T_FACE_WOLF,
        _ => tex::T_FACE_SPIDER,
    }
}

#[allow(clippy::too_many_arguments)]
fn mob_face_quad(
    fb: &mut Fb,
    cache: &TileCache,
    cam: &Camera,
    basis: &[(f32, f32, f32); 3],
    fl: &FrameLight,
    kind: u8,
    cx: f32,
    cy: f32,
    cz: f32,
    fx: f32,
    fz: f32,
    half_w: f32,
    half_h: f32,
    hurt: bool,
) {
    if hurt {
        return;
    }
    let off = 0.006;
    let center = (cx + fx * off, cy, cz + fz * off);
    let right = (fz, 0.0, -fx);
    let up = (0.0, 1.0, 0.0);
    let p = |sr: f32, su: f32| {
        (
            center.0 + right.0 * half_w * sr + up.0 * half_h * su,
            center.1 + right.1 * half_w * sr + up.1 * half_h * su,
            center.2 + right.2 * half_w * sr + up.2 * half_h * su,
        )
    };
    fb.emit_tile_quad(
        cache,
        mob_face_tile(kind),
        [p(-1.0, 1.0), p(1.0, 1.0), p(1.0, -1.0), p(-1.0, -1.0)],
        [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)],
        cam,
        basis,
        center,
        (fx, 0.0, fz),
        fl,
        0.96,
    );
}

fn draw_mob_model(
    fb: &mut Fb,
    cache: &TileCache,
    cam: &Camera,
    basis: &[(f32, f32, f32); 3],
    fl: &FrameLight,
    m: crate::mob::MobView,
    hw: f32,
    h: f32,
    base: (u8, u8, u8),
    legc: (u8, u8, u8),
    hurt: bool,
) {
    let (x, y, z) = (
        m.x as f32 / BLOCK as f32,
        m.y as f32 / BLOCK as f32,
        m.z as f32 / BLOCK as f32,
    );
    let face_tile = mob_face_tile(m.kind);
    let flash = m.priming || m.hurt || m.charged;
    // Ground shadow decal (thin translucent box just above the floor).
    if !crate::mob::is_flyer(m.kind) {
        let r = (hw * 1.5).clamp(0.28, 0.66);
        mob_box(fb, cam, basis, fl, x - r, y + 0.012, z - r, x + r, y + 0.016, z + r, (0, 0, 0), 0.32, false);
    }
    if m.kind == crate::mob::DRAGON {
        draw_dragon_model(fb, cam, basis, fl, x, y, z, hw, h);
        return;
    }
    let (fx, fz) = mob_facing_axis(m.facing);
    let legs = (x - cam.x).powi(2) + (z - cam.z).powi(2) < 16.0 * 16.0
        && !crate::mob::is_flyer(m.kind);
    let biped = matches!(
        m.kind,
        crate::mob::ZOMBIE
            | crate::mob::SKELETON
            | crate::mob::SAPPER
            | crate::mob::WRAITH
            | crate::mob::VILLAGER
            | crate::mob::EMBER
            | crate::mob::CHARRED_SK
    );
    if biped {
        let leg_h = h * 3.0 / 8.0;
        let lw = hw * 0.5;
        let sw = if legs { mob_gait(m.walk, hw * 0.5, false) } else { 0.0 };
        if legs {
            let (ax, az) = (fx * sw, fz * sw);
            mob_box(fb, cam, basis, fl, x - hw + ax, y, z - lw + az, x + ax, y + leg_h, z + lw + az, legc, 1.0, hurt);
            mob_box(fb, cam, basis, fl, x - ax, y, z - lw - az, x + hw - ax, y + leg_h, z + lw - az, legc, 1.0, hurt);
        }
        let body_y0 = if legs { y + leg_h } else { y };
        let body_y1 = y + h * 13.0 / 16.0;
        mob_hide_box(fb, cache, cam, basis, fl, x - hw, body_y0, z - lw, x + hw, body_y1, z + lw, base, face_tile, flash);
        if m.kind != crate::mob::SAPPER {
            let aw = hw / 3.0;
            let arm_y1 = body_y1 - h / 16.0;
            let arm_y0 = arm_y1 - h * 5.0 / 16.0;
            let zom = m.kind == crate::mob::ZOMBIE;
            let (ox, oz) = if zom { (fx * hw, fz * hw) } else { (0.0, 0.0) };
            let asw = if zom { 0.0 } else { -sw };
            let (sx, sz) = (fx * asw, fz * asw);
            mob_box(fb, cam, basis, fl, x - hw - aw * 2.0 + ox, arm_y0, z - aw + oz + sz, x - hw + ox, arm_y1, z + aw + oz + sz, legc, 1.0, hurt);
            mob_box(fb, cam, basis, fl, x + hw + ox, arm_y0, z - aw + oz - sz, x + hw + aw * 2.0 + ox, arm_y1, z + aw + oz - sz, legc, 1.0, hurt);
        }
        let hh = hw * 0.75;
        mob_box(fb, cam, basis, fl, x - hh, body_y1, z - hh, x + hh, y + h, z + hh, base, 1.0, hurt);
        mob_face_quad(fb, cache, cam, basis, fl, m.kind, x + fx * hh, (body_y1 + y + h) * 0.5, z + fz * hh, fx, fz, hh * 0.92, (y + h - body_y1) * 0.46, hurt);
        // Eyes/mouth accent on the front of the head for readable facing.
        let (ex, ez) = (fx * hh, fz * hh);
        if m.kind == crate::mob::WRAITH {
            mob_box(fb, cam, basis, fl, x - hh * 0.55 + ex, body_y1 + (y + h - body_y1) * 0.45, z - hh * 0.55 + ez, x - hh * 0.15 + ex, body_y1 + (y + h - body_y1) * 0.65, z + hh * 0.55 + ez, (200, 90, 240), 1.0, false);
        }
    } else if m.kind == crate::mob::CHICKEN {
        // Two legs, small body, wings and a beak.
        let leg_h = h * 0.35;
        let lw = hw * 0.22;
        if legs {
            let s = mob_gait(m.walk, hw * 0.25, false);
            let (s1, s2) = (fx * s, fz * s);
            mob_box(fb, cam, basis, fl, x - hw * 0.38 - lw + s1, y, z - lw + s2, x - hw * 0.38 + lw + s1, y + leg_h, z + lw + s2, (226, 190, 50), 1.0, hurt);
            mob_box(fb, cam, basis, fl, x + hw * 0.38 - lw - s1, y, z - lw - s2, x + hw * 0.38 + lw - s1, y + leg_h, z + lw - s2, (226, 190, 50), 1.0, hurt);
        }
        let long_x = hw * (1.0 + fx.abs() * 0.25);
        let long_z = hw * (1.0 + fz.abs() * 0.25);
        let body_y0 = if legs { y + leg_h } else { y };
        let body_y1 = y + h * 0.72;
        mob_hide_box(fb, cache, cam, basis, fl, x - long_x, body_y0, z - long_z, x + long_x, body_y1, z + long_z, base, face_tile, flash);
        let wing = mob_scale(base, 86, 100);
        let wx = hw * 0.35;
        mob_box(fb, cam, basis, fl, x - long_x - wx, body_y0 + h * 0.1, z - long_z * 0.6, x - long_x, body_y1 - h * 0.1, z + long_z * 0.6, wing, 1.0, hurt);
        mob_box(fb, cam, basis, fl, x + long_x, body_y0 + h * 0.1, z - long_z * 0.6, x + long_x + wx, body_y1 - h * 0.1, z + long_z * 0.6, wing, 1.0, hurt);
        let hh = hw * 0.42;
        let (hx, hz) = (fx * (long_x + hh * 0.8), fz * (long_z + hh * 0.8));
        let hy0 = body_y1 - h * 0.25;
        mob_box(fb, cam, basis, fl, x + hx - hh, hy0, z + hz - hh, x + hx + hh, hy0 + h * 0.42, z + hz + hh, base, 1.0, hurt);
        mob_face_quad(fb, cache, cam, basis, fl, m.kind, x + hx + fx * hh, hy0 + h * 0.21, z + hz + fz * hh, fx, fz, hh * 0.85, h * 0.19, hurt);
        let (bx, bz) = (fx * (long_x + hh * 1.7), fz * (long_z + hh * 1.7));
        mob_box(fb, cam, basis, fl, x + bx - hh * 0.3, hy0 + h * 0.12, z + bz - hh * 0.3, x + bx + hh * 0.3, hy0 + h * 0.28, z + bz + hh * 0.3, (230, 180, 40), 1.0, false);
        // Red wattle under the beak.
        mob_box(fb, cam, basis, fl, x + hx - hh * 0.15, hy0, z + hz - hh * 0.15, x + hx + hh * 0.15, hy0 + h * 0.12, z + hz + hh * 0.15, (200, 40, 40), 1.0, false);
    } else if m.kind == crate::mob::SPIDER {
        // Two body segments and eight splayed legs.
        let low = 0.42;
        let body = (44, 36, 42);
        let dark = (26, 24, 28);
        let bx = hw * 0.62;
        let bz = hw * 0.9;
        let (ax, az) = (-fx * hw * 0.35, -fz * hw * 0.35);
        mob_box(fb, cam, basis, fl, x + ax - bx, y + h * 0.18, z + az - bz, x + ax + bx, y + h * low, z + az + bz, body, 1.0, hurt);
        let (hx, hz) = (fx * hw * 0.5, fz * hw * 0.5);
        mob_box(fb, cam, basis, fl, x + hx - bx * 0.75, y + h * 0.14, z + hz - bz * 0.75, x + hx + bx * 0.75, y + h * (low - 0.08), z + hz + bz * 0.75, dark, 1.0, hurt);
        mob_face_quad(fb, cache, cam, basis, fl, m.kind, x + hx + fx * bx * 0.75, y + h * (0.14 + low - 0.08) * 0.5, z + hz + fz * bz * 0.75, fx, fz, bx * 0.66, h * (low - 0.22) * 0.45, hurt);
        let legc_sp = (30, 26, 30);
        for side in [-1.0f32, 1.0] {
            for k in 0..4 {
                let along = (k as f32 - 1.5) * hw * 0.34;
                let (px, pz) = (fx * along, fz * along);
                let reach = hw * (0.95 + if k == 1 || k == 2 { 0.25 } else { 0.0 });
                mob_box(
                    fb, cam, basis, fl,
                    x + px + if side < 0.0 { -reach } else { bx * 0.6 },
                    y + h * 0.12,
                    z + pz - hw * 0.10,
                    x + px + if side < 0.0 { -bx * 0.6 } else { reach },
                    y + h * 0.34,
                    z + pz + hw * 0.10,
                    legc_sp, 1.0, hurt,
                );
            }
        }
    } else if crate::mob::is_flyer(m.kind) {
        let body = base;
        let wing = mob_scale(base, 78, 100);
        let bob = mob_gait(m.walk, h * 0.08, false);
        mob_hide_box(fb, cache, cam, basis, fl, x - hw * 0.7, y + h * 0.25 + bob, z - hw * 0.9, x + hw * 0.7, y + h * 0.78 + bob, z + hw * 0.9, body, face_tile, flash);
        let flare = if m.kind == crate::mob::WAILER { 2.1 } else { 1.7 };
        mob_box(fb, cam, basis, fl, x - hw * flare, y + h * 0.42 + bob, z - hw * 0.55, x - hw * 0.6, y + h * 0.60 + bob, z + hw * 0.55, wing, 1.0, hurt);
        mob_box(fb, cam, basis, fl, x + hw * 0.6, y + h * 0.42 + bob, z - hw * 0.55, x + hw * flare, y + h * 0.60 + bob, z + hw * 0.55, wing, 1.0, hurt);
        let hh = hw * 0.45;
        let (hx, hz) = (fx * (hw * 1.0), fz * (hw * 1.0));
        mob_box(fb, cam, basis, fl, x + hx - hh, y + h * 0.40 + bob, z + hz - hh, x + hx + hh, y + h * 0.86 + bob, z + hz + hh, body, 1.0, hurt);
        mob_face_quad(fb, cache, cam, basis, fl, m.kind, x + hx + fx * hh, y + h * 0.63 + bob, z + hz + fz * hh, fx, fz, hh * 0.86, h * 0.19, hurt);
    } else {
        // Quadruped (pig, cow, sheep, wolf).
        let leg_h = h * 2.0 / 5.0;
        let lw = hw / 3.0;
        let sx = hw - lw;
        let long_x = hw + fx.abs() * hw * 0.5;
        let long_z = hw + fz.abs() * hw * 0.5;
        let sitting = m.sit;
        if legs && !sitting {
            let s1 = mob_gait(m.walk, hw * 0.28, false);
            let s2 = mob_gait(m.walk, hw * 0.28, true);
            let leg = |fb: &mut Fb, cx: f32, cz: f32, sw: f32| {
                let (ax, az) = (fx * sw, fz * sw);
                mob_box(fb, cam, basis, fl, cx - lw + ax, y, cz - lw + az, cx + lw + ax, y + leg_h, cz + lw + az, legc, 1.0, hurt);
            };
            leg(fb, x - sx, z - long_z + lw, s1);
            leg(fb, x + sx, z - long_z + lw, s2);
            leg(fb, x - sx, z + long_z - lw, s2);
            leg(fb, x + sx, z + long_z - lw, s1);
        }
        let body_y0 = if legs && !sitting { y + leg_h } else { y };
        let body_y1 = if sitting { y + h * 0.75 } else { y + h };
        mob_hide_box(fb, cache, cam, basis, fl, x - long_x, body_y0, z - long_z, x + long_x, body_y1, z + long_z, base, face_tile, flash);
        // Sitting wolf keeps its tail flat behind and head up.
        if sitting {
            let (tx, tz) = (-fx * (long_x + hw * 0.6), -fz * (long_z + hw * 0.6));
            mob_box(fb, cam, basis, fl, x + tx - hw * 0.3, y, z + tz - hw * 0.3, x + tx + hw * 0.3, y + hw * 0.4, z + tz + hw * 0.3, base, 1.0, hurt);
        }
        let hh = hw * 0.75;
        let hy0 = body_y1 - h * 2.0 / 5.0;
        let (hx, hz) = (fx * (long_x + hh), fz * (long_z + hh));
        mob_box(fb, cam, basis, fl, x + hx - hh, hy0, z + hz - hh, x + hx + hh, hy0 + h * 2.0 / 5.0, z + hz + hh, base, 1.0, hurt);
        mob_face_quad(fb, cache, cam, basis, fl, m.kind, x + hx + fx * hh, hy0 + h * 0.20, z + hz + fz * hh, fx, fz, hh * 0.90, h * 0.18, hurt);
        // Snout / muzzle in front of the head.
        let (mxp, mzp) = (fx * (long_x + hh * 2.0), fz * (long_z + hh * 2.0));
        let snout = mob_scale(base, 82, 100);
        mob_box(fb, cam, basis, fl, x + mxp - hh * 0.42, hy0 + h * 0.03, z + mzp - hh * 0.42, x + mxp + hh * 0.42, hy0 + h * 0.17, z + mzp + hh * 0.42, snout, 1.0, hurt);
        if m.kind == crate::mob::WOLF {
            // Ears and tail so a wolf reads apart from a sheep.
            let ear = mob_scale(base, 68, 100);
            let h0 = hy0 + h * 0.40;
            mob_box(fb, cam, basis, fl, x + hx - hh * 0.8, h0, z + hz - hh * 0.5, x + hx - hh * 0.35, h0 + h * 0.14, z + hz + hh * 0.5, ear, 1.0, hurt);
            mob_box(fb, cam, basis, fl, x + hx + hh * 0.35, h0, z + hz - hh * 0.5, x + hx + hh * 0.8, h0 + h * 0.14, z + hz + hh * 0.5, ear, 1.0, hurt);
            let (tx, tz) = (-fx * (long_x + hw * 0.45), -fz * (long_z + hw * 0.45));
            mob_box(fb, cam, basis, fl, x + tx - hw * 0.28, body_y1 - h * 0.25, z + tz - hw * 0.28, x + tx + hw * 0.28, body_y1, z + tz + hw * 0.28, ear, 1.0, hurt);
        }
        if m.kind == crate::mob::COW {
            // Horns.
            let horn = (224, 214, 190);
            let h0 = hy0 + h * 0.31;
            mob_box(fb, cam, basis, fl, x + hx - hh * 0.95, h0, z + hz - hh * 0.2, x + hx - hh * 0.60, h0 + h * 0.12, z + hz + hh * 0.2, horn, 1.0, false);
            mob_box(fb, cam, basis, fl, x + hx + hh * 0.60, h0, z + hz - hh * 0.2, x + hx + hh * 0.95, h0 + h * 0.12, z + hz + hh * 0.2, horn, 1.0, false);
        }
        if m.kind == crate::mob::SHEEP {
            // Wool fluff cap.
            let wool = (236, 236, 230);
            mob_box(fb, cam, basis, fl, x - long_x * 0.95, body_y1 - h * 0.02, z - long_z * 0.95, x + long_x * 0.95, body_y1 + h * 0.07, z + long_z * 0.95, wool, 1.0, hurt);
        }
        if m.kind == crate::mob::PIG {
            let nose = (222, 130, 142);
            let (nx, nz) = (fx * (long_x + hh * 2.55), fz * (long_z + hh * 2.55));
            mob_box(fb, cam, basis, fl, x + nx - hh * 0.22, hy0 + h * 0.06, z + nz - hh * 0.22, x + nx + hh * 0.22, hy0 + h * 0.16, z + nz + hh * 0.22, nose, 1.0, false);
        }
    }
}

fn mob_color(kind: u8) -> (u8, u8, u8) {
    use crate::mob;
    match kind {
        mob::PIG => (236, 150, 160),
        mob::COW => (96, 64, 42),
        mob::SHEEP => (220, 220, 214),
        mob::CHICKEN => (236, 232, 200),
        mob::ZOMBIE => (66, 132, 74),
        mob::SKELETON => (200, 200, 204),
        mob::SAPPER => (54, 168, 64),
        mob::WRAITH => (18, 18, 24),
        mob::EMBER => (240, 176, 40),
        mob::WAILER => (222, 222, 218),
        mob::CHARRED_SK => (44, 46, 42),
        mob::WOLF => (206, 202, 196),
        mob::VILLAGER => (140, 106, 78),
        mob::DRAGON => (36, 28, 48),
        _ => (44, 44, 50),
    }
}

pub fn collect_lights(world: &World, px: f32, _py: f32, pz: f32) -> Vec<(f32, f32, f32, u8)> {
    let mut out = Vec::new();
    let dim = world.dim;
    for (&(kd, cx, cz), blk) in &world.chunks {
        if kd != dim {
            continue;
        }
        let ox = cx * CW;
        let oz = cz * CW;
        if (ox as f32 - px).abs() > 24.0 || (oz as f32 - pz).abs() > 24.0 {
            continue;
        }
        for ly in 0..CH as usize {
            for lz in 0..CWU {
                for lx in 0..CWU {
                    let b = blk[lidx(lx, ly, lz)];
                    let k = kind_of(b);
                    let tier = if k == crate::TORCH || k == crate::RSTORCH {
                        3u8
                    } else if k == crate::LUMISTONE || k == crate::FIRE || crate::is_lava(b) {
                        2u8
                    } else {
                        0
                    };
                    if tier != 0 {
                        let x = ox as f32 + lx as f32 + 0.5;
                        let z = oz as f32 + lz as f32 + 0.5;
                        if (x - px).abs() + (z - pz).abs() < 20.0 && out.len() < 64 {
                            out.push((x, ly as f32 + 0.5, z, tier));
                        }
                    }
                }
            }
        }
    }
    out
}

fn is_opaque_cull(b: u8) -> bool {
    if b == AIR {
        return false;
    }
    let k = kind_of(b);
    if crate::is_water(b) || crate::is_lava(b) || blocks::is_cross_plant(b) || k == crate::FIRE {
        return false;
    }
    // Full-cube solids, including leaves/glass (fancy leaves are approximated
    // as full cubes for culling; they still draw their own faces).
    shape::solid(b) == shape::Solid::Full && !shape::is_shape(b)
}

/// Render the world and sky into `fb`. `day` is the world clock in sim ticks.
#[allow(clippy::too_many_arguments)]
pub fn render_scene(
    fb: &mut Fb,
    cache: &TileCache,
    world: &World,
    cam: &Camera,
    day: u32,
    pick: Pick,
    render_dist_chunks: i32,
    rain: i32,
    thunder: i32,
    flash: i32,
    held_torch: bool,
) {
    let fl = sky_light_weather(day, rain, thunder, flash);
    let dim = world.dim;
    // Sky gradient.
    for y in 0..fb.h {
        let t = y as f32 / fb.h as f32;
        let k = t.powf(1.4);
        let r = (fl.sky_zenith.0 + (fl.sky_horizon.0 - fl.sky_zenith.0) * k) as u8;
        let g = (fl.sky_zenith.1 + (fl.sky_horizon.1 - fl.sky_zenith.1) * k) as u8;
        let b = (fl.sky_zenith.2 + (fl.sky_horizon.2 - fl.sky_zenith.2) * k) as u8;
        let c = rgb(r, g, b);
        let row = y * fb.w;
        fb.px[row..row + fb.w].fill(c);
    }
    fb.clear_z();

    // Sun and moon as billboards along the sky arc.
    let frac = (day % crate::DAY_LEN) as f32 / crate::DAY_LEN as f32;
    let sun_ang = frac * std::f32::consts::TAU;
    let dirs = [(sun_ang, rgb(255, 244, 190)), (sun_ang + std::f32::consts::PI, rgb(220, 225, 240))];
    let basis = cam.basis();
    for (ang, col) in dirs {
        // Sun rises +X/sets -X, arcs overhead through +Y.
        let wx = ang.cos();
        let wy = ang.sin();
        let wz = 0.15;
        let dx = wx * basis[0].0 + wy * basis[0].1 + wz * basis[0].2;
        let dy = wx * basis[1].0 + wy * basis[1].1 + wz * basis[1].2;
        let dz = wx * basis[2].0 + wy * basis[2].1 + wz * basis[2].2;
        if dz > 0.05 {
            let sx = 160.0 + dx / dz * FOCAL;
            let sy = 120.0 + dy / dz * FOCAL;
            let r = (5.0 / dz).clamp(4.0, 18.0) as i32;
            for yy in -r..=r {
                for xx in -r..=r {
                    if xx * xx + yy * yy <= r * r {
                        fb.put(sx as i32 + xx, sy as i32 + yy, col);
                    }
                }
            }
        }
    }

    let mut lights = collect_lights(world, cam.x, cam.y, cam.z);
    if held_torch && lights.len() < 64 {
        lights.push((cam.x, cam.y, cam.z, 3));
    }
    let pcx = floor_div((cam.x * BLOCK as f32) as i32, CW * BLOCK);
    let pcz = floor_div((cam.z * BLOCK as f32) as i32, CW * BLOCK);
    let mut parts = [shape::EMPTY; shape::MAX_PARTS];

    for (&(kd, cx, cz), blk) in &world.chunks {
        if kd != dim {
            continue;
        }
        if (cx - pcx).abs() > render_dist_chunks || (cz - pcz).abs() > render_dist_chunks {
            continue;
        }
        let ox = cx * CW;
        let oz = cz * CW;
        // Chunk sky tops for cheap cave/shade lighting.
        let mut sky_top = [0u8; CWU * CWU];
        for lz in 0..CWU {
            for lx in 0..CWU {
                let mut top = 0u8;
                for ly in (1..CH as usize).rev() {
                    if is_opaque_cull(blk[lidx(lx, ly, lz)]) {
                        top = (ly + 1) as u8;
                        break;
                    }
                }
                sky_top[lz * CWU + lx] = top;
            }
        }
        for ly in 0..CH as usize {
            for lz in 0..CWU {
                for lx in 0..CWU {
                    let b = blk[lidx(lx, ly, lz)];
                    if b == AIR {
                        continue;
                    }
                    let k = kind_of(b);
                    let (bx, by, bz) = (ox + lx as i32, ly as i32, oz + lz as i32);
                    if crate::is_water(b) || crate::is_lava(b) {
                        let tile = blocks::face_tile(b, 0);
                        let alpha = if crate::is_water(b) { 0.62 } else { 0.95 };
                        // top face
                        let above = world.get(dim, bx, by + 1, bz);
                        let sky_dark = if by as u8 >= sky_top[lz * CWU + lx] {
                            1.0
                        } else {
                            0.5
                        };
                        let mut tiles = [shape::NO_TILE; 6];
                        if !is_opaque_cull(above) && !crate::is_water(above) && !crate::is_lava(above) {
                            tiles[2] = tile;
                        }
                        for d in [0usize, 1, 4, 5] {
                            let (nx, nz) = match d {
                                0 => (bx + 1, bz),
                                1 => (bx - 1, bz),
                                4 => (bx, bz + 1),
                                _ => (bx, bz - 1),
                            };
                            let nb = world.get(dim, nx, by, nz);
                            if !is_opaque_cull(nb) && !crate::is_water(nb) && !crate::is_lava(nb) {
                                tiles[d] = tile;
                            }
                        }
                        if crate::is_water(b) && by > 0 {
                            // only draw surface/edges
                        }
                        fb.emit_box(
                            cache,
                            cam,
                            &basis,
                            bx,
                            by,
                            bz,
                            0.0,
                            0.0,
                            0.0,
                            1.0,
                            0.9,
                            1.0,
                            &tiles,
                            &lights,
                            sky_dark,
                            alpha,
                            &fl,
                            None,
                        );
                        continue;
                    }
                    if blocks::is_cross_plant(b) {
                        let tile = blocks::face_tile(b, 0);
                        let (x0, x1) = if lx >= CWU { (0.0, 1.0) } else { (0.0, 1.0) };
                        let _ = (x0, x1);
                        let x = bx as f32;
                        let y = by as f32;
                        let z = bz as f32;
                        let sky_dark = if by as u8 >= sky_top[lz * CWU + lx] {
                            1.0
                        } else {
                            0.45
                        };
                        // Two crossed diagonal billboards.
                        for (ax, az, bx2, bz2, nx, nz) in [
                            (x, z, x + 1.0, z + 1.0, 0.707, 0.707),
                            (x + 1.0, z, x, z + 1.0, -0.707, 0.707),
                        ] {
                            let corners = [
                                (ax, y + 1.0, az),
                                (bx2, y + 1.0, bz2),
                                (bx2, y, bz2),
                                (ax, y, az),
                            ];
                            let uvs = [(0.0, 0.0), (16.0, 0.0), (16.0, 16.0), (0.0, 16.0)];
                            let center = (x + 0.5, y + 0.5, z + 0.5);
                            // force two-sided draw by calling once per facing
                            fb.emit_quad(
                                cache,
                                tile,
                                corners,
                                uvs,
                                cam,
                                &basis,
                                center,
                                (nx, 0.2, nz),
                                &lights,
                                sky_dark,
                                0.95,
                                1.0,
                                &fl,
                            );
                            fb.emit_quad(
                                cache,
                                tile,
                                corners,
                                uvs,
                                cam,
                                &basis,
                                center,
                                (-nx, 0.2, -nz),
                                &lights,
                                sky_dark,
                                0.95,
                                1.0,
                                &fl,
                            );
                        }
                        continue;
                    }
                    let sky_dark = if by as u8 >= sky_top[lz * CWU + lx] {
                        1.0
                    } else {
                        // Under cover: check if open to sky on either side (simple)
                        0.45
                    };
                    let nparts = shape::parts(b, &mut parts);
                    if nparts > 0 && shape::is_shape(b) {
                        for pi in 0..nparts {
                            let pt = &parts[pi];
                            let tiles = pt.tile;
                            let alpha = if b == crate::GLASS { 0.7 } else { 1.0 };
                            fb.emit_box(
                                cache,
                                cam,
                                &basis,
                                bx,
                                by,
                                bz,
                                pt.b[0] as f32 / 16.0,
                                pt.b[1] as f32 / 16.0,
                                pt.b[2] as f32 / 16.0,
                                pt.b[3] as f32 / 16.0,
                                pt.b[4] as f32 / 16.0,
                                pt.b[5] as f32 / 16.0,
                                &tiles,
                                &lights,
                                sky_dark,
                                alpha,
                                &fl,
                                None,
                            );
                        }
                        continue;
                    }
                    // Full cube: emit only faces bordering non-opaque cells.
                    let mut tiles = [shape::NO_TILE; 6];
                    for d in 0..6 {
                        let (nx, ny, nz) = (
                            bx + crate::DIRS[d].0,
                            by + crate::DIRS[d].1,
                            bz + crate::DIRS[d].2,
                        );
                        let nb = if d == 0 && lx + 1 < CWU && ny == by && nz == bz {
                            blk[lidx(lx + 1, ly, lz)]
                        } else if d == 1 && lx > 0 && ny == by && nz == bz {
                            blk[lidx(lx - 1, ly, lz)]
                        } else if d == 4 && lz + 1 < CWU && ny == by && nx == bx {
                            blk[lidx(lx, ly, lz + 1)]
                        } else if d == 5 && lz > 0 && ny == by && nx == bx {
                            blk[lidx(lx, ly, lz - 1)]
                        } else if d == 2 && ly + 1 < CH as usize && nx == bx && nz == bz {
                            blk[lidx(lx, ly + 1, lz)]
                        } else if d == 3 && ly > 0 && nx == bx && nz == bz {
                            blk[lidx(lx, ly - 1, lz)]
                        } else {
                            world.get(dim, nx, ny, nz)
                        };
                        if !is_opaque_cull(nb) || k == crate::GLASS || k == crate::LEAVES {
                            if !is_opaque_cull(nb) {
                                tiles[d] = blocks::face_tile(b, d);
                            } else if (k == crate::GLASS || k == crate::LEAVES)
                                && nb != b
                            {
                                tiles[d] = blocks::face_tile(b, d);
                            }
                        }
                    }
                    let alpha = match k {
                        crate::GLASS => 0.72,
                        crate::LEAVES => 1.0,
                        _ => 1.0,
                    };
                    let all_none = tiles.iter().all(|&t| t == shape::NO_TILE);
                    if !all_none {
                        fb.emit_box(
                            cache,
                            cam,
                            &basis,
                            bx,
                            by,
                            bz,
                            0.0,
                            0.0,
                            0.0,
                            1.0,
                            1.0,
                            1.0,
                            &tiles,
                            &lights,
                            sky_dark,
                            alpha,
                            &fl,
                            None,
                        );
                    }
                }
            }
        }
    }

    // Target block outline.
    if pick.hit {
        let x0 = pick.bx as f32;
        let y0 = pick.by as f32;
        let z0 = pick.bz as f32;
        let x1 = x0 + 1.0;
        let y1 = y0 + 1.0;
        let z1 = z0 + 1.0;
        let corners = [
            (x0, y0, z0),
            (x1, y0, z0),
            (x1, y0, z1),
            (x0, y0, z1),
            (x0, y1, z0),
            (x1, y1, z0),
            (x1, y1, z1),
            (x0, y1, z1),
        ];
        let edges = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        let mut proj = [(0.0f32, 0.0f32, 0.0f32); 8];
        for (i, c) in corners.iter().enumerate() {
            let dx = c.0 - cam.x;
            let dy = c.1 - cam.y;
            let dz = c.2 - cam.z;
            let cx = dx * basis[0].0 + dy * basis[0].1 + dz * basis[0].2;
            let cy = dx * basis[1].0 + dy * basis[1].1 + dz * basis[1].2;
            let cz = dx * basis[2].0 + dy * basis[2].1 + dz * basis[2].2;
            if cz > 0.05 {
                proj[i] = (160.0 + cx * FOCAL / cz, 120.0 + cy * FOCAL / cz, cz);
            } else {
                proj[i].2 = -1.0;
            }
        }
        for (a, b) in edges {
            if proj[a].2 > 0.0 && proj[b].2 > 0.0 {
                fb.line(
                    proj[a].0 as i32,
                    proj[a].1 as i32,
                    proj[b].0 as i32,
                    proj[b].1 as i32,
                    rgb(20, 20, 20),
                );
            }
        }
    }
}


/// Rain streaks and lightning flash over the rendered scene.
pub fn draw_weather(fb: &mut Fb, sim: &crate::sim::Sim, frame: u32) {
    let rain = sim.rain();
    if rain > 0 {
        let n = (rain * 70 / 255) as usize;
        for i in 0..n {
            let h = (i as u32)
                .wrapping_mul(2_654_435_761)
                .wrapping_add(frame.wrapping_mul(97_531));
            let x = (h >> 8) as i32 % fb.w as i32;
            let y = ((h >> 16) as i32 + (frame as i32 * 11) + i as i32 * 37) % fb.h as i32;
            let len = 5 + ((h >> 24) & 3) as i32;
            for k in 0..len {
                fb.blend(x - k / 2, y + k, rgb(170, 190, 220), 0.35);
            }
        }
    }
    let flash = sim.flash();
    if flash > 0 {
        let a = (flash as f32 / 255.0 * 0.28).min(0.35);
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, rgb(200, 205, 255), a);
    }
}
