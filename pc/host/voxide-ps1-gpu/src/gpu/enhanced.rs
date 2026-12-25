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
    BlendMode, DITHER_OFFSETS, RAW_TEXTURE_TINT,
};
use super::{Gpu, TexSampler, VRAM_HEIGHT, VRAM_WIDTH};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Native screen region mirrored at high resolution (the PS1 game renders
/// 320x240 double-buffered inside VRAM y 0..480).
const ENH_W: usize = 320;
/// Native-width 16:9 widescreen framebuffer (426x240 at scale 1).
const ENH_WIDE: usize = 426;
const ENH_H: usize = 512;

#[derive(Clone, Copy)]
struct TintLut {
    key: (u32, u32, u32),
    valid: bool,
    r: [u16; 16 * 32],
    g: [u16; 16 * 32],
    b: [u16; 16 * 32],
}

impl TintLut {
    const fn new() -> Self {
        Self {
            key: (0, 0, 0),
            valid: false,
            r: [0; 16 * 32],
            g: [0; 16 * 32],
            b: [0; 16 * 32],
        }
    }
}

pub struct Enhanced {
    scale: usize,
    geometry: bool,
    filter: bool,
    wide: bool,
    pixels: Vec<u16>,
    width: usize,
    height: usize,
    tint_lut: TintLut,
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
            tint_lut: TintLut::new(),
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

const MAX_RASTER_WORKERS: usize = 15;

struct RasterSlot {
    epoch: AtomicU64,
    job: AtomicUsize,
}

impl RasterSlot {
    const fn new() -> Self {
        Self {
            epoch: AtomicU64::new(0),
            job: AtomicUsize::new(0),
        }
    }
}

#[derive(Clone, Copy)]
struct RasterJob {
    run: unsafe fn(*const ()),
    ctx: *const (),
}

struct RasterPool {
    threads: Vec<std::thread::Thread>,
    workers: usize,
}

static RASTER_SLOTS: OnceLock<Vec<RasterSlot>> = OnceLock::new();
static RASTER_POOL: OnceLock<RasterPool> = OnceLock::new();
static RASTER_JOB_SEQ: AtomicU64 = AtomicU64::new(1);
static RASTER_DONE: AtomicU32 = AtomicU32::new(0);

fn raster_worker(idx: usize) {
    let slots = RASTER_SLOTS.get().expect("raster slots");
    let slot = &slots[idx];
    let mut seen = 0u64;
    let mut spin = 0u32;
    loop {
        let epoch = slot.epoch.load(Ordering::Acquire);
        if epoch != seen {
            seen = epoch;
            let job = slot.job.load(Ordering::Acquire) as *const RasterJob;
            // SAFETY: the dispatcher keeps the job/context alive until this
            // worker increments RASTER_DONE, and row ranges are disjoint.
            unsafe { ((*job).run)((*job).ctx) };
            RASTER_DONE.fetch_add(1, Ordering::Release);
            spin = 0;
            continue;
        }
        spin += 1;
        if spin < 20_000 {
            std::hint::spin_loop();
        } else {
            std::thread::park();
            spin = 0;
        }
    }
}

fn raster_pool() -> &'static RasterPool {
    RASTER_POOL.get_or_init(|| {
        let avail = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        // Logical CPUs often include SMT; use physical cores as worker
        // threads plus the calling thread.
        let total_threads = (avail / 2).clamp(1, 8);
        let want = total_threads.saturating_sub(1).min(MAX_RASTER_WORKERS);
        RASTER_SLOTS.get_or_init(|| (0..want).map(|_| RasterSlot::new()).collect());
        let mut threads = Vec::new();
        for i in 0..want {
            if let Ok(t) = std::thread::Builder::new()
                .name(format!("voxide-raster-{i}"))
                .spawn(move || raster_worker(i))
            {
                threads.push(t.thread().clone());
            }
        }
        let workers = threads.len();
        RasterPool { threads, workers }
    })
}

/// Run `f(y0, y1)` over disjoint inclusive row bands, using the persistent
/// raster worker pool for triangles large enough to amortise the wakeup.
fn parallel_rows<F: Fn(i32, i32) + Sync>(y0: i32, y1: i32, work_est: usize, f: F) {
    if y0 > y1 {
        return;
    }
    let rows = y1 - y0 + 1;
    let pool = raster_pool();
    if pool.workers == 0 || work_est < 2048 || rows < 2 {
        f(y0, y1);
        return;
    }
    let target_chunks = (pool.workers + 1) * 4;
    let chunk_rows = ((rows as usize + target_chunks - 1) / target_chunks).max(2) as i32;
    let total_chunks = ((rows + chunk_rows - 1) / chunk_rows) as u32;
    if total_chunks <= 1 {
        f(y0, y1);
        return;
    }
    let used = pool.workers.min((total_chunks as usize).saturating_sub(1));
    let y_end = y1;

    struct Ctx<F: Fn(i32, i32) + Sync> {
        f: F,
        next: AtomicU32,
        total: u32,
        y0: i32,
        y_end: i32,
        chunk_rows: i32,
    }
    unsafe fn tramp<F: Fn(i32, i32) + Sync>(ctx: *const ()) {
        let c = &*(ctx as *const Ctx<F>);
        loop {
            let chunk = c.next.fetch_add(1, Ordering::Relaxed);
            if chunk >= c.total {
                break;
            }
            let sy = c.y0 + chunk as i32 * c.chunk_rows;
            let ey = (sy + c.chunk_rows - 1).min(c.y_end);
            (c.f)(sy, ey);
        }
    }

    let ctx = Ctx {
        f,
        next: AtomicU32::new(0),
        total: total_chunks,
        y0,
        y_end,
        chunk_rows,
    };
    let job = RasterJob {
        run: tramp::<F>,
        ctx: &ctx as *const _ as *const (),
    };
    let seq = RASTER_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
    RASTER_DONE.store(0, Ordering::Release);
    let slots = RASTER_SLOTS.get().expect("raster slots");
    for i in 0..used {
        let slot = &slots[i];
        slot.job
            .store(&job as *const _ as usize, Ordering::Relaxed);
        slot.epoch.store(seq, Ordering::Release);
        pool.threads[i].unpark();
    }
    unsafe { tramp::<F>(&ctx as *const _ as *const ()) };
    while RASTER_DONE.load(Ordering::Acquire) < used as u32 {
        std::hint::spin_loop();
    }
}

/// Precomputed edge-equation coefficients for one projected triangle.
#[derive(Clone, Copy)]
struct TriRaster {
    a: [f64; 3],
    b: [f64; 3],
    c: [f64; 3],
    /// Reciprocal of |a| (0 for vertical edges).
    inv_a: [f64; 3],
    top: [bool; 3],
    eps: f64,
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
}

#[inline(always)]
fn l_inside(l: f64, top: bool, eps: f64) -> bool {
    if top { l >= -eps } else { l > eps }
}

/// Integer pixel span of a triangle on scanline `py`, with the reference
/// top-left fill rule. Returns inclusive `x`.
#[inline]
fn row_span(tr: &TriRaster, py: i32) -> Option<(i32, i32)> {
    let yf = py as f64;
    let row = [
        tr.b[0] * yf + tr.c[0],
        tr.b[1] * yf + tr.c[1],
        tr.b[2] * yf + tr.c[2],
    ];
    let mut lo = tr.x0;
    let mut hi = tr.x1;
    for i in 0..3 {
        let ai = tr.a[i];
        let thr = if tr.top[i] { -tr.eps } else { tr.eps };
        if ai > 0.0 {
            let x = (thr - row[i]) * tr.inv_a[i];
            let xi = if tr.top[i] {
                x.ceil() as i32
            } else {
                x.floor() as i32 + 1
            };
            if xi > lo {
                lo = xi;
            }
        } else if ai < 0.0 {
            let x = (row[i] - thr) * tr.inv_a[i];
            let xi = if tr.top[i] {
                x.floor() as i32
            } else {
                x.ceil() as i32 - 1
            };
            if xi < hi {
                hi = xi;
            }
        } else if !l_inside(row[i], tr.top[i], tr.eps) {
            return None;
        }
    }
    if lo > hi {
        return None;
    }
    let inside_at = |px: i32| -> bool {
        let xf = px as f64;
        for i in 0..3 {
            if !l_inside(tr.a[i] * xf + row[i], tr.top[i], tr.eps) {
                return false;
            }
        }
        true
    };
    while lo <= hi && !inside_at(lo) {
        lo += 1;
    }
    while hi >= lo && !inside_at(hi) {
        hi -= 1;
    }
    if lo > hi { None } else { Some((lo, hi)) }
}

/// Inline 4bpp texture fetch for the enhanced hot loops (same math as
/// `TexSampler::sample`, without the depth switch/Option).
#[inline(always)]
fn sample4_fast(tex: &TexSampler, vram: &[u16], clut: &[u16; 256], u: f64, v: f64) -> u16 {
    if tex.page_y >= VRAM_HEIGHT as u16 {
        return 0;
    }
    let uu = u.floor() as i32 as u16;
    let vv = v.floor() as i32 as u16;
    let uu = ((uu & 0xff) & !tex.mask_x) | (tex.off_x & tex.mask_x);
    let vv = ((vv & 0xff) & !tex.mask_y) | (tex.off_y & tex.mask_y);
    let row = ((tex.page_y.wrapping_add(vv) as usize) & (VRAM_HEIGHT - 1)) * VRAM_WIDTH;
    let col = ((tex.page_x.wrapping_add(uu >> 2)) as usize) & (VRAM_WIDTH - 1);
    let word = vram[row + col];
    let idx = ((word >> ((uu & 3) << 2)) & 0xf) as usize;
    clut[idx]
}

#[inline(always)]
fn interp_coeffs(tr: &TriRaster, q: [f64; 3]) -> (f64, f64, f64) {
    (
        tr.a[0] * q[0] + tr.a[1] * q[1] + tr.a[2] * q[2],
        tr.b[0] * q[0] + tr.b[1] * q[1] + tr.b[2] * q[2],
        tr.c[0] * q[0] + tr.c[1] * q[1] + tr.c[2] * q[2],
    )
}

#[allow(clippy::too_many_arguments)]
fn raster_textured_fast<const PERSP: bool, const GOURAUD: bool, const DITHER: bool>(
    pixels: &mut [u16],
    width: usize,
    scale: i32,
    vram: &[u16],
    tex: &TexSampler,
    clut: &[u16; 256],
    tr: &TriRaster,
    uvs: [(u16, u16); 3],
    iw: [f64; 3],
    tint: (u32, u32, u32),
    lut: Option<&TintLut>,
    cols: [[f64; 3]; 3],
    semi: bool,
    blend: BlendMode,
) {
    let u0 = [uvs[0].0 as f64, uvs[1].0 as f64, uvs[2].0 as f64];
    let v0 = [uvs[0].1 as f64, uvs[1].1 as f64, uvs[2].1 as f64];
    let (ua, ub, uc) = interp_coeffs(tr, u0);
    let (va, vb, vc) = interp_coeffs(tr, v0);
    let (da, db, dc) = if PERSP {
        interp_coeffs(tr, iw)
    } else {
        (0.0, 0.0, 0.0)
    };
    let (una, unb, unc) = if PERSP {
        interp_coeffs(tr, [u0[0] * iw[0], u0[1] * iw[1], u0[2] * iw[2]])
    } else {
        (0.0, 0.0, 0.0)
    };
    let (vna, vnb, vnc) = if PERSP {
        interp_coeffs(tr, [v0[0] * iw[0], v0[1] * iw[1], v0[2] * iw[2]])
    } else {
        (0.0, 0.0, 0.0)
    };
    let (ra, rb, rc, ga, gb, gc, ba, bb, bc) = if GOURAUD {
        let (ra, rb, rc) = interp_coeffs(tr, [cols[0][0], cols[1][0], cols[2][0]]);
        let (ga, gb, gc) = interp_coeffs(tr, [cols[0][1], cols[1][1], cols[2][1]]);
        let (ba, bb, bc) = interp_coeffs(tr, [cols[0][2], cols[1][2], cols[2][2]]);
        (ra, rb, rc, ga, gb, gc, ba, bb, bc)
    } else {
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
    };
    let lut = lut.unwrap_or(&ZERO_LUT);
    let pixel_ptr = pixels.as_mut_ptr() as usize;
        let work_est = ((tr.x1 - tr.x0 + 1) as usize) * ((tr.y1 - tr.y0 + 1) as usize);
        parallel_rows(tr.y0, tr.y1, work_est, move |ry0, ry1| {
            let pixels = unsafe {
                core::slice::from_raw_parts_mut(
                    (pixel_ptr as *mut u16).add(ry0 as usize * width),
                    (ry1 - ry0 + 1) as usize * width,
                )
            };
            for py in ry0..=ry1 {
        let Some((lo, hi)) = row_span(tr, py) else {
            continue;
        };
        let yf = py as f64;
        let xf = lo as f64;
        let mut u = ua * xf + ub * yf + uc;
        let mut v = va * xf + vb * yf + vc;
        let mut un = una * xf + unb * yf + unc;
        let mut vn = vna * xf + vnb * yf + vnc;
        let mut den = da * xf + db * yf + dc;
        let mut rr = ra * xf + rb * yf + rc;
        let mut gg = ga * xf + gb * yf + gc;
        let mut bbv = ba * xf + bb * yf + bc;
        let row_base = (py - ry0) as usize * width;
        let (mut phase_x, mut sub) = if DITHER {
            let nx = lo / scale;
            (((nx & 3) as usize), lo - nx * scale)
        } else {
            (0, 0)
        };
        let phase_y = if DITHER { ((py / scale) & 3) as usize } else { 0 };
        let mut px = lo;
        loop {
            let (su, sv) = if PERSP {
                let inv = 1.0 / den;
                (un * inv, vn * inv)
            } else {
                (u, v)
            };
            let texel = sample4_fast(tex, vram, clut, su, sv);
            if texel != 0 {
                let shaded = if GOURAUD {
                    let cr = rr.round().clamp(0.0, 255.0) as u32;
                    let cg = gg.round().clamp(0.0, 255.0) as u32;
                    let cb = bbv.round().clamp(0.0, 255.0) as u32;
                    if DITHER {
                        let tr5 = (texel & 31) as u32;
                        let tg5 = ((texel >> 5) & 31) as u32;
                        let tb5 = ((texel >> 10) & 31) as u32;
                        let r8 = ((cr * (tr5 << 3)) >> 7).min(255) as i32;
                        let g8 = ((cg * (tg5 << 3)) >> 7).min(255) as i32;
                        let b8 = ((cb * (tb5 << 3)) >> 7).min(255) as i32;
                        let off = DITHER_OFFSETS[(phase_y << 2) | phase_x];
                        let r5 = ((r8 + off).clamp(0, 255) >> 3) as u16;
                        let g5 = ((g8 + off).clamp(0, 255) >> 3) as u16;
                        let b5 = ((b8 + off).clamp(0, 255) >> 3) as u16;
                        r5 | (g5 << 5) | (b5 << 10) | (texel & 0x8000)
                    } else {
                        let tr5 = (texel & 31) as u32;
                        let tg5 = ((texel >> 5) & 31) as u32;
                        let tb5 = ((texel >> 10) & 31) as u32;
                        ((cr * tr5) >> 7).min(31) as u16
                            | ((((cg * tg5) >> 7).min(31) as u16) << 5)
                            | ((((cb * tb5) >> 7).min(31) as u16) << 10)
                            | (texel & 0x8000)
                    }
                } else if DITHER {
                    let i = ((phase_y << 2) | phase_x) * 32;
                    lut.r[i + (texel & 31) as usize]
                        | lut.g[i + ((texel >> 5) & 31) as usize]
                        | lut.b[i + ((texel >> 10) & 31) as usize]
                        | (texel & 0x8000)
                } else {
                    let tr5 = (texel & 31) as u32;
                    let tg5 = ((texel >> 5) & 31) as u32;
                    let tb5 = ((texel >> 10) & 31) as u32;
                    ((tint.0 * tr5) >> 7).min(31) as u16
                        | ((((tint.1 * tg5) >> 7).min(31) as u16) << 5)
                        | ((((tint.2 * tb5) >> 7).min(31) as u16) << 10)
                        | (texel & 0x8000)
                };
                let idx = row_base + px as usize;
                if semi && (texel & 0x8000) != 0 {
                    pixels[idx] = blend_pixel(pixels[idx], shaded, blend);
                } else {
                    pixels[idx] = shaded;
                }
            }
            if px >= hi {
                break;
            }
            px += 1;
            if PERSP {
                un += una;
                vn += vna;
                den += da;
            } else {
                u += ua;
                v += va;
            }
            if GOURAUD {
                rr += ra;
                gg += ga;
                bbv += ba;
            }
            if DITHER {
                sub += 1;
                if sub == scale {
                    sub = 0;
                    phase_x = (phase_x + 1) & 3;
                }
            }
        }
    }
        });
}

#[allow(clippy::too_many_arguments)]
fn raster_raw_fast<const PERSP: bool>(
    pixels: &mut [u16],
    width: usize,
    vram: &[u16],
    tex: &TexSampler,
    clut: &[u16; 256],
    tr: &TriRaster,
    uvs: [(u16, u16); 3],
    iw: [f64; 3],
    semi: bool,
    blend: BlendMode,
) {
    let u0 = [uvs[0].0 as f64, uvs[1].0 as f64, uvs[2].0 as f64];
    let v0 = [uvs[0].1 as f64, uvs[1].1 as f64, uvs[2].1 as f64];
    let (ua, ub, uc) = interp_coeffs(tr, u0);
    let (va, vb, vc) = interp_coeffs(tr, v0);
    let (da, db, dc) = if PERSP {
        interp_coeffs(tr, iw)
    } else {
        (0.0, 0.0, 0.0)
    };
    let (una, unb, unc) = if PERSP {
        interp_coeffs(tr, [u0[0] * iw[0], u0[1] * iw[1], u0[2] * iw[2]])
    } else {
        (0.0, 0.0, 0.0)
    };
    let (vna, vnb, vnc) = if PERSP {
        interp_coeffs(tr, [v0[0] * iw[0], v0[1] * iw[1], v0[2] * iw[2]])
    } else {
        (0.0, 0.0, 0.0)
    };
    let pixel_ptr = pixels.as_mut_ptr() as usize;
        let work_est = ((tr.x1 - tr.x0 + 1) as usize) * ((tr.y1 - tr.y0 + 1) as usize);
        parallel_rows(tr.y0, tr.y1, work_est, move |ry0, ry1| {
            let pixels = unsafe {
                core::slice::from_raw_parts_mut(
                    (pixel_ptr as *mut u16).add(ry0 as usize * width),
                    (ry1 - ry0 + 1) as usize * width,
                )
            };
            for py in ry0..=ry1 {
        let Some((lo, hi)) = row_span(tr, py) else {
            continue;
        };
        let yf = py as f64;
        let xf = lo as f64;
        let mut u = ua * xf + ub * yf + uc;
        let mut v = va * xf + vb * yf + vc;
        let mut un = una * xf + unb * yf + unc;
        let mut vn = vna * xf + vnb * yf + vnc;
        let mut den = da * xf + db * yf + dc;
        let row_base = (py - ry0) as usize * width;
        for px in lo..=hi {
            let (su, sv) = if PERSP {
                let inv = 1.0 / den;
                (un * inv, vn * inv)
            } else {
                (u, v)
            };
            let texel = sample4_fast(tex, vram, clut, su, sv);
            if texel != 0 {
                let idx = row_base + px as usize;
                if semi && (texel & 0x8000) != 0 {
                    pixels[idx] = blend_pixel(pixels[idx], texel, blend);
                } else {
                    pixels[idx] = texel;
                }
            }
            if PERSP {
                un += una;
                vn += vna;
                den += da;
            } else {
                u += ua;
                v += va;
            }
        }
    }
        });
}

fn raster_shaded_fast<const DITHER: bool>(
    pixels: &mut [u16],
    width: usize,
    scale: i32,
    tr: &TriRaster,
    cols: [[f64; 3]; 3],
    blend: BlendMode,
) {
    let (ra, rb, rc) = interp_coeffs(tr, [cols[0][0], cols[1][0], cols[2][0]]);
    let (ga, gb, gc) = interp_coeffs(tr, [cols[0][1], cols[1][1], cols[2][1]]);
    let (ba, bb, bc) = interp_coeffs(tr, [cols[0][2], cols[1][2], cols[2][2]]);
    let pixel_ptr = pixels.as_mut_ptr() as usize;
        let work_est = ((tr.x1 - tr.x0 + 1) as usize) * ((tr.y1 - tr.y0 + 1) as usize);
        parallel_rows(tr.y0, tr.y1, work_est, move |ry0, ry1| {
            let pixels = unsafe {
                core::slice::from_raw_parts_mut(
                    (pixel_ptr as *mut u16).add(ry0 as usize * width),
                    (ry1 - ry0 + 1) as usize * width,
                )
            };
            for py in ry0..=ry1 {
        let Some((lo, hi)) = row_span(tr, py) else {
            continue;
        };
        let yf = py as f64;
        let xf = lo as f64;
        let mut r = ra * xf + rb * yf + rc;
        let mut g = ga * xf + gb * yf + gc;
        let mut b = ba * xf + bb * yf + bc;
        let row_base = (py - ry0) as usize * width;
        let (mut phase_x, mut sub) = if DITHER {
            let nx = lo / scale;
            (((nx & 3) as usize), lo - nx * scale)
        } else {
            (0, 0)
        };
        let phase_y = if DITHER { ((py / scale) & 3) as usize } else { 0 };
        for px in lo..=hi {
            let rr = r.round().clamp(0.0, 255.0) as i32;
            let gg = g.round().clamp(0.0, 255.0) as i32;
            let bb_ = b.round().clamp(0.0, 255.0) as i32;
            let color = if DITHER {
                let off = DITHER_OFFSETS[(phase_y << 2) | phase_x];
                let cr = ((rr + off).clamp(0, 255) >> 3) as u16;
                let cg = ((gg + off).clamp(0, 255) >> 3) as u16;
                let cb = ((bb_ + off).clamp(0, 255) >> 3) as u16;
                cr | (cg << 5) | (cb << 10)
            } else {
                rgb24_to_bgr15(rr as u32 | ((gg as u32) << 8) | ((bb_ as u32) << 16))
            };
            let idx = row_base + px as usize;
            if blend == BlendMode::Opaque {
                pixels[idx] = color;
            } else {
                pixels[idx] = blend_pixel(pixels[idx], color, blend);
            }
            r += ra;
            g += ga;
            b += ba;
            if DITHER {
                sub += 1;
                if sub == scale {
                    sub = 0;
                    phase_x = (phase_x + 1) & 3;
                }
            }
        }
    }
        });
}

fn raster_mono_fast(
    pixels: &mut [u16],
    width: usize,
    tr: &TriRaster,
    color: u16,
    blend: BlendMode,
) {
    let pixel_ptr = pixels.as_mut_ptr() as usize;
        let work_est = ((tr.x1 - tr.x0 + 1) as usize) * ((tr.y1 - tr.y0 + 1) as usize);
        parallel_rows(tr.y0, tr.y1, work_est, move |ry0, ry1| {
            let pixels = unsafe {
                core::slice::from_raw_parts_mut(
                    (pixel_ptr as *mut u16).add(ry0 as usize * width),
                    (ry1 - ry0 + 1) as usize * width,
                )
            };
            for py in ry0..=ry1 {
        let Some((lo, hi)) = row_span(tr, py) else {
            continue;
        };
        let start = (py - ry0) as usize * width + lo as usize;
        let end = (py - ry0) as usize * width + hi as usize;
        if blend == BlendMode::Opaque {
            pixels[start..=end].fill(color);
        } else {
            for p in &mut pixels[start..=end] {
                *p = blend_pixel(*p, color, blend);
            }
        }
    }
        });
}

const ZERO_LUT: TintLut = TintLut::new();

impl Enhanced {
    #[inline]
    fn ensure_tint_lut(&mut self, tint: (u32, u32, u32)) {
        if self.tint_lut.valid && self.tint_lut.key == tint {
            return;
        }
        for phase in 0..16 {
            let off = DITHER_OFFSETS[phase];
            let base = phase * 32;
            for t in 0..32u32 {
                let r8 = (((tint.0 * (t << 3)) >> 7).min(255)) as i32;
                let g8 = (((tint.1 * (t << 3)) >> 7).min(255)) as i32;
                let b8 = (((tint.2 * (t << 3)) >> 7).min(255)) as i32;
                let r5 = ((r8 + off).clamp(0, 255) >> 3) as u16;
                let g5 = ((g8 + off).clamp(0, 255) >> 3) as u16;
                let b5 = ((b8 + off).clamp(0, 255) >> 3) as u16;
                self.tint_lut.r[base + t as usize] = r5;
                self.tint_lut.g[base + t as usize] = g5 << 5;
                self.tint_lut.b[base + t as usize] = b5 << 10;
            }
        }
        self.tint_lut.key = tint;
        self.tint_lut.valid = true;
    }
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
        resolved: Option<[(f64, f64, Option<f64>); 3]>,
    ) {
        let s = self.scale;
        let rv = resolved.unwrap_or_else(|| {
            [
                resolve_vertex(verts[0], pp),
                resolve_vertex(verts[1], pp),
                resolve_vertex(verts[2], pp),
            ]
        });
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

        // Normalized edge equations (same top-left rule as the reference
        // loop) let the fast rasterizer walk integer spans per scanline with
        // incremental interpolation instead of per-pixel edge multiplies.
        let k = sign * inv_abs_area;
        let mut ta = [0.0f64; 3];
        let mut tb = [0.0f64; 3];
        let mut tc = [0.0f64; 3];
        let mut inv_a = [0.0f64; 3];
        for i in 0..3 {
            let ia = (i + 1) % 3;
            let ib = (i + 2) % 3;
            let (ax, ay) = p[ia];
            let (bx, by) = p[ib];
            let dx = bx - ax;
            let dy = by - ay;
            ta[i] = -dy * k;
            tb[i] = dx * k;
            tc[i] = (-0.5 * dy + 0.5 * dx + dy * ax - dx * ay) * k;
            inv_a[i] = if ta[i] > 0.0 {
                1.0 / ta[i]
            } else if ta[i] < 0.0 {
                1.0 / -ta[i]
            } else {
                0.0
            };
        }
        let tr = TriRaster {
            a: ta,
            b: tb,
            c: tc,
            inv_a,
            top: top_left,
            eps: 1e-6 * inv_abs_area,
            x0,
            x1,
            y0,
            y1,
        };

        let use_persp = pp.geometry
            && matches!(mode, TriMode::Textured { .. })
            && rv.iter().all(|r| r.2.is_some());
        let iw = [
            rv[0].2.map(|d| 1.0 / d).unwrap_or(1.0),
            rv[1].2.map(|d| 1.0 / d).unwrap_or(1.0),
            rv[2].2.map(|d| 1.0 / d).unwrap_or(1.0),
        ];

        // Fast path for the common no-mask primitives. Mono/Shaded (sky, UI
        // panels/lines, clouds) do not need a texture; textured primitives
        // take it when they are un-filtered 4bpp (the block/font atlas).
        if !pp.mask_check && !pp.mask_set {
            match mode {
                TriMode::Mono { color, mode } => {
                    let Enhanced { pixels, width, .. } = self;
                    raster_mono_fast(pixels, *width, &tr, *color, *mode);
                    return;
                }
                TriMode::Shaded { cols, mode } => {
                    let cols = [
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
                    ];
                    let Enhanced { pixels, width, scale, .. } = self;
                    if pp.dither {
                        raster_shaded_fast::<true>(
                            pixels, *width, *scale as i32, &tr, cols, *mode,
                        );
                    } else {
                        raster_shaded_fast::<false>(
                            pixels, *width, *scale as i32, &tr, cols, *mode,
                        );
                    }
                    return;
                }
                TriMode::Textured { .. } => {}
            }
            if !pp.filter {
                if let Some(tex) = tex {
                    if tex.depth == 0 && tex.page_y < VRAM_HEIGHT as u16 {
                        if let TriMode::Textured {
                            uvs,
                            tint,
                            raw,
                            gouraud,
                            semi,
                            blend,
                        } = mode
                        {
                            if *raw {
                                let Enhanced { pixels, width, .. } = self;
                                if use_persp {
                                    raster_raw_fast::<true>(
                                        pixels, *width, vram, tex, clut, &tr, *uvs, iw, *semi,
                                        *blend,
                                    );
                                } else {
                                    raster_raw_fast::<false>(
                                        pixels, *width, vram, tex, clut, &tr, *uvs, iw, *semi,
                                        *blend,
                                    );
                                }
                                return;
                            }
                            if let Some(gc) = gouraud {
                                let cols = [
                                    [
                                        (gc[0] & 0xff) as f64,
                                        ((gc[0] >> 8) & 0xff) as f64,
                                        ((gc[0] >> 16) & 0xff) as f64,
                                    ],
                                    [
                                        (gc[1] & 0xff) as f64,
                                        ((gc[1] >> 8) & 0xff) as f64,
                                        ((gc[1] >> 16) & 0xff) as f64,
                                    ],
                                    [
                                        (gc[2] & 0xff) as f64,
                                        ((gc[2] >> 8) & 0xff) as f64,
                                        ((gc[2] >> 16) & 0xff) as f64,
                                    ],
                                ];
                                macro_rules! call_gouraud {
                                    ($persp:expr, $dith:expr) => {{
                                        let Enhanced { pixels, width, scale, .. } = self;
                                        raster_textured_fast::<$persp, true, $dith>(
                                            pixels,
                                            *width,
                                            *scale as i32,
                                            vram,
                                            tex,
                                            clut,
                                            &tr,
                                            *uvs,
                                            iw,
                                            *tint,
                                            None,
                                            cols,
                                            *semi,
                                            *blend,
                                        );
                                    }};
                                }
                                match (use_persp, pp.dither) {
                                    (true, true) => call_gouraud!(true, true),
                                    (true, false) => call_gouraud!(true, false),
                                    (false, true) => call_gouraud!(false, true),
                                    (false, false) => call_gouraud!(false, false),
                                }
                                return;
                            }
                            if pp.dither {
                                self.ensure_tint_lut(*tint);
                            }
                            macro_rules! call_flat {
                                ($persp:expr, $dith:expr) => {{
                                    let Enhanced {
                                        pixels,
                                        width,
                                        scale,
                                        tint_lut,
                                        ..
                                    } = self;
                                    raster_textured_fast::<$persp, false, $dith>(
                                        pixels,
                                        *width,
                                        *scale as i32,
                                        vram,
                                        tex,
                                        clut,
                                        &tr,
                                        *uvs,
                                        iw,
                                        *tint,
                                        Some(tint_lut),
                                        [[0.0; 3]; 3],
                                        *semi,
                                        *blend,
                                    );
                                }};
                            }
                            match (use_persp, pp.dither) {
                                (true, true) => call_flat!(true, true),
                                (true, false) => call_flat!(true, false),
                                (false, true) => call_flat!(false, true),
                                (false, false) => call_flat!(false, false),
                            }
                            return;
                        }
                    }
                }
            }
        }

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
        resolved: Option<[(f64, f64, Option<f64>); 4]>,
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
            resolved.map(|r| [r[1], r[3], r[2]]),
        );
        self.draw_tri_internal(
            vram,
            tex,
            clut,
            pp,
            [verts[0], verts[1], verts[2]],
            &mode_b,
            None,
            resolved.map(|r| [r[0], r[1], r[2]]),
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
        if self.pc_mode {
            self.enhanced.configure(1, false, false, false);
        } else {
            self.enhanced.configure(scale, geometry, filter, wide);
        }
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
        enhanced.draw_tri_internal(words, None, &[0; 256], &pp, v, &mode, None, None);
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
        enhanced.draw_tri_internal(words, None, &[0; 256], &pp, v, &mode, None, None);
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
        enhanced.draw_tri_internal(words, Some(&tex), &clut, &pp, v, &mode, None, None);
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
        enhanced.draw_quad_internal(words, None, &[0; 256], &pp, v, mode, None);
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
        enhanced.draw_quad_internal(words, None, &[0; 256], &pp, v, mode, None);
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
        // Projected world quads are matched as a complete four-vertex group
        // from the GTE side channel, giving them true floating-point screen
        // positions and camera depths without ambiguous per-pixel SXY lookup.
        let keys = [
            (v[0].0 - pp.draw_offset_x, v[0].1 - pp.draw_offset_y),
            (v[1].0 - pp.draw_offset_x, v[1].1 - pp.draw_offset_y),
            (v[2].0 - pp.draw_offset_x, v[2].1 - pp.draw_offset_y),
            (v[3].0 - pp.draw_offset_x, v[3].1 - pp.draw_offset_y),
        ];
        let group = if pp.geometry {
            voxide_pgxp::lookup_quad(keys)
        } else {
            None
        };
        // Screen-axis-aligned textured quads are 2D UI/text/sprites (no PGXP
        // quad group): keep native pixel vertices and sample at the same
        // native pixel UVs as the PS1 GPU. A projected world face that happens
        // to be screen-axis-aligned still uses the geometry-corrected path.
        let axis_aligned =
            v[0].1 == v[1].1 && v[2].1 == v[3].1 && v[0].0 == v[2].0 && v[1].0 == v[3].0;
        if axis_aligned && group.is_none() {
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
        let sf = pp.scale as f64;
        let resolved = group.map(|q| {
            q.map(|p| {
                (
                    (p.x + pp.draw_offset_x as f64) * sf,
                    (p.y + pp.draw_offset_y as f64) * sf,
                    if p.depth > 0.0 { Some(p.depth) } else { None },
                )
            })
        });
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
        enhanced.draw_quad_internal(words, Some(&tex), &clut, &pp, v, mode, resolved);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_rows_covers_every_row_exactly_once() {
        let (w, h) = (640usize, 480usize);
        let mut buf = vec![0u16; w * h];
        let ptr = buf.as_mut_ptr() as usize;
        for rep in 0..8u16 {
            buf.fill(0xdead);
            parallel_rows(0, h as i32 - 1, w * h, move |y0, y1| {
                let rows = (y1 - y0 + 1) as usize;
                let slice = unsafe {
                    core::slice::from_raw_parts_mut(
                        (ptr as *mut u16).add(y0 as usize * w),
                        rows * w,
                    )
                };
                for y in 0..rows {
                    let py = y0 as usize + y;
                    let base = rep.wrapping_mul(977).wrapping_add(py as u16);
                    for x in 0..w {
                        slice[y * w + x] = base.wrapping_add(x as u16);
                    }
                }
            });
            for py in 0..h {
                let base = rep.wrapping_mul(977).wrapping_add(py as u16);
                for x in 0..w {
                    assert_eq!(buf[py * w + x], base.wrapping_add(x as u16));
                }
            }
        }
    }
}
