//! High-precision projected-vertex side channel for PC-exclusive geometry
//! correction.
//!
//! The PS1 GTE writes integer screen coordinates into SXY registers and the
//! GPU accepts only integer 11-bit vertices. That quantisation is the source
//! of the console's visible vertex jitter ("wobble"), and the GTE's fixed
//! point divide also limits projection precision. Here the host GTE wrapper
//! records the float projection of every RTPS/RTPT alongside the integer
//! SXY the game actually sees. The enhanced rasterizer looks vertices up by
//! their integer coordinates and uses the float position and camera depth
//! for subpixel placement and perspective-correct texturing.
//!
//! Geometry is keyed on the integer SXY values, with a small spatial
//! tolerance so corners nudged by the game's T-junction seal still resolve to
//! their subpixel projection. A frame boundary clears the cache after the
//! GPU has consumed it.

use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct Projected {
    /// Integer screen coordinates the PS1 GTE produced (and the game saw).
    pub ix: i16,
    pub iy: i16,
    /// High-precision screen position in the same coordinate space.
    pub x: f64,
    pub y: f64,
    /// Camera-space depth (`IR3`/`MAC3`) used for perspective-correct UVs.
    /// Non-positive means the vertex could not be projected meaningfully and
    /// the rasterizer treats the primitive as affine.
    pub depth: f64,
}

/// How far a primitive vertex may differ from a cached GTE vertex and still
/// match (the game's T-junction seal grows opaque corners by up to 3 px per
/// axis, so up to ~4.2 px in Euclidean distance).
pub const MATCH_RADIUS: i32 = 5;

struct Cache {
    entries: Vec<Projected>,
    exact: HashMap<u32, usize>,
    buckets: HashMap<u32, Vec<usize>>,
    quads: Vec<[Projected; 4]>,
    quad_buckets: HashMap<u32, Vec<usize>>,
    tris: Vec<[Projected; 3]>,
    tri_buckets: HashMap<u32, Vec<usize>>,
}

impl Cache {
    fn new() -> Self {
        Self {
            entries: Vec::with_capacity(16384),
            exact: HashMap::with_capacity(16384),
            buckets: HashMap::with_capacity(4096),
            quads: Vec::with_capacity(4096),
            quad_buckets: HashMap::with_capacity(1024),
            tris: Vec::with_capacity(8192),
            tri_buckets: HashMap::with_capacity(2048),
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.exact.clear();
        for v in self.buckets.values_mut() {
            v.clear();
        }
        self.buckets.clear();
        self.quads.clear();
        for v in self.quad_buckets.values_mut() {
            v.clear();
        }
        self.quad_buckets.clear();
        self.tris.clear();
        for v in self.tri_buckets.values_mut() {
            v.clear();
        }
        self.tri_buckets.clear();
    }

    #[inline]
    fn exact_key(x: i16, y: i16) -> u32 {
        ((x as u16 as u32) << 16) | (y as u16 as u32)
    }

    #[inline]
    fn bucket_key(x: i16, y: i16) -> u32 {
        let bx = (i32::from(x)).div_euclid(8) as i16 as u16 as u32;
        let by = (i32::from(y)).div_euclid(8) as i16 as u16 as u32;
        (bx << 16) | by
    }

    fn push(&mut self, p: Projected) {
        // Keep the cache bounded if a frame projects an unusual amount of
        // geometry without presenting.
        if self.entries.len() >= 131_072 {
            self.clear();
        }
        let idx = self.entries.len();
        self.entries.push(p);
        self.exact.insert(Self::exact_key(p.ix, p.iy), idx);
        self.buckets
            .entry(Self::bucket_key(p.ix, p.iy))
            .or_default()
            .push(idx);
    }

    fn lookup(&self, x: i32, y: i32) -> Option<Projected> {
        let xi = x.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let yi = y.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        if let Some(&idx) = self.exact.get(&Self::exact_key(xi, yi)) {
            let mut p = self.entries[idx];
            // If multiple GTE vertices landed on the same integer pixel, the
            // most recent is the one in the current packet batch.
            return Some(patch_delta(&mut p, x, y));
        }
        // Spatial search for sealed/grown corners.
        let bx = i32::from(xi).div_euclid(8);
        let by = i32::from(yi).div_euclid(8);
        let mut best: Option<(i32, Projected)> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let key = (((bx + dx) as i16 as u16 as u32) << 16)
                    | ((by + dy) as i16 as u16 as u32);
                if let Some(bucket) = self.buckets.get(&key) {
                    for &idx in bucket {
                        let p = self.entries[idx];
                        let ddx = i32::from(p.ix) - x;
                        let ddy = i32::from(p.iy) - y;
                        if ddx * ddx + ddy * ddy > MATCH_RADIUS * MATCH_RADIUS {
                            continue;
                        }
                        let d = ddx.abs() + ddy.abs();
                        if best.map_or(true, |(bd, _)| d < bd) {
                            best = Some((d, p));
                        }
                    }
                }
            }
        }
        best.map(|(_, p)| {
            let mut p = p;
            patch_delta(&mut p, x, y)
        })
    }

    fn push_quad(&mut self, q: [Projected; 4]) {
        if self.quads.len() >= 32_768 {
            self.quads.clear();
            self.quad_buckets.clear();
        }
        let idx = self.quads.len();
        self.quads.push(q);
        self.quad_buckets
            .entry(Self::bucket_key(q[0].ix, q[0].iy))
            .or_default()
            .push(idx);
    }

    fn lookup_quad(&self, keys: [(i32, i32); 4], radius: i32, patch: bool) -> Option<[Projected; 4]> {
        let x0 = keys[0].0.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let y0 = keys[0].1.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let bx = i32::from(x0).div_euclid(8);
        let by = i32::from(y0).div_euclid(8);
        let r2 = radius * radius;
        let mut best: Option<(i32, [Projected; 4])> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let key = (((bx + dx) as i16 as u16 as u32) << 16)
                    | ((by + dy) as i16 as u16 as u32);
                if let Some(bucket) = self.quad_buckets.get(&key) {
                    for &idx in bucket {
                        let q = self.quads[idx];
                        let mut score = 0i32;
                        let mut ok = true;
                        for i in 0..4 {
                            let ddx = i32::from(q[i].ix) - keys[i].0;
                            let ddy = i32::from(q[i].iy) - keys[i].1;
                            let d2 = ddx * ddx + ddy * ddy;
                            if d2 > r2 {
                                ok = false;
                                break;
                            }
                            score += d2;
                        }
                        if ok && best.map_or(true, |(bs, _)| score < bs) {
                            let mut out = q;
                            if patch {
                                for i in 0..4 {
                                    out[i] = patch_delta(&mut out[i], keys[i].0, keys[i].1);
                                }
                            }
                            best = Some((score, out));
                        }
                    }
                }
            }
        }
        best.map(|(_, q)| q)
    }

    fn push_tri(&mut self, t: [Projected; 3]) {
        if self.tris.len() >= 65_536 {
            self.tris.clear();
            self.tri_buckets.clear();
        }
        let idx = self.tris.len();
        self.tris.push(t);
        self.tri_buckets
            .entry(Self::bucket_key(t[0].ix, t[0].iy))
            .or_default()
            .push(idx);
    }

    fn lookup_tri(&self, keys: [(i32, i32); 3], radius: i32) -> Option<[Projected; 3]> {
        let x0 = keys[0].0.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let y0 = keys[0].1.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let bx = i32::from(x0).div_euclid(8);
        let by = i32::from(y0).div_euclid(8);
        let r2 = radius * radius;
        let mut best: Option<(i32, [Projected; 3])> = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let key = (((bx + dx) as i16 as u16 as u32) << 16)
                    | ((by + dy) as i16 as u16 as u32);
                if let Some(bucket) = self.tri_buckets.get(&key) {
                    for &idx in bucket {
                        let t = self.tris[idx];
                        let mut score = 0i32;
                        let mut ok = true;
                        for i in 0..3 {
                            let ddx = i32::from(t[i].ix) - keys[i].0;
                            let ddy = i32::from(t[i].iy) - keys[i].1;
                            let d2 = ddx * ddx + ddy * ddy;
                            if d2 > r2 {
                                ok = false;
                                break;
                            }
                            score += d2;
                        }
                        if ok && best.map_or(true, |(bs, _)| score < bs) {
                            let mut out = t;
                            for i in 0..3 {
                                out[i] = patch_delta(&mut out[i], keys[i].0, keys[i].1);
                            }
                            best = Some((score, out));
                        }
                    }
                }
            }
        }
        best.map(|(_, t)| t)
    }
}

#[inline]
fn patch_delta(p: &mut Projected, x: i32, y: i32) -> Projected {
    // If the primitive's integer vertex was nudged (seal), carry the same
    // whole-pixel delta onto the subpixel position.
    p.x += (x - i32::from(p.ix)) as f64;
    p.y += (y - i32::from(p.iy)) as f64;
    *p
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::new());
}

pub fn record(ix: i16, iy: i16, x: f64, y: f64, depth: f64) {
    if !x.is_finite() || !y.is_finite() || !depth.is_finite() {
        return;
    }
    if depth <= 1.0 {
        return;
    }
    // The GTE saturates screen coordinates at +-1023/+-511. Keep the depth
    // for perspective-correct texturing, but clamp the subpixel correction to
    // the integer screen key when the float projection is far outside the
    // rail (otherwise one saturated corner's true position is not a stable
    // geometric vertex for the game's clamped/offscreen face stream).
    let (rx, ry) = if (x - f64::from(ix)).abs() > 2.0 || (y - f64::from(iy)).abs() > 2.0 {
        (f64::from(ix), f64::from(iy))
    } else {
        (x, y)
    };
    CACHE.with(|c| {
        c.borrow_mut().push(Projected {
            ix,
            iy,
            x: rx,
            y: ry,
            depth,
        })
    });
}

/// Record a complete projected quad (RTPT triple + following RTPS) in vertex
/// order. The enhanced rasterizer matches all four corners together, which
/// disambiguates vertices that collapse onto the same saturated/quantised SXY
/// and gives every face exact float vertex positions + camera depths.
pub fn record_quad(q: [Projected; 4]) {
    if q.iter().any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.depth.is_finite() || p.depth <= 1.0) {
        return;
    }
    CACHE.with(|c| c.borrow_mut().push_quad(q));
}

/// Resolve a quad's four integer screen corners against recorded GTE quads.
/// Returns the matched quad with subpixel float positions and depths.
pub fn lookup_quad(keys: [(i32, i32); 4]) -> Option<[Projected; 4]> {
    CACHE.with(|c| c.borrow().lookup_quad(keys, 6, true))
}

/// Like [`lookup_quad`] but returns the pre-seal floating-point positions
/// unchanged. The PC GPU renderer uses this so the integer T-junction seal
/// does not make modern subpixel vertices jump a whole pixel per frame.
pub fn lookup_quad_unsealed(keys: [(i32, i32); 4]) -> Option<[Projected; 4]> {
    CACHE.with(|c| c.borrow().lookup_quad(keys, 6, false))
}

/// Record a complete projected triangle (software-projected near cell) in
/// vertex order. Matching all three corners together disambiguates clipped
/// vertices that land on the same/nearby integer pixels at different depths.
pub fn record_tri(t: [Projected; 3]) {
    if t.iter().any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.depth.is_finite() || p.depth <= 1.0) {
        return;
    }
    CACHE.with(|c| c.borrow_mut().push_tri(t));
}

/// Resolve a triangle's three integer screen corners against recorded near
/// triangle groups.
pub fn lookup_tri(keys: [(i32, i32); 3]) -> Option<[Projected; 3]> {
    CACHE.with(|c| c.borrow().lookup_tri(keys, 4))
}

/// Resolve a primitive vertex given its integer screen coordinates.
/// Returns `(high_precision_x, high_precision_y, depth)`.
pub fn lookup(x: i32, y: i32) -> Option<(f64, f64, f64)> {
    CACHE.with(|c| {
        c.borrow()
            .lookup(x, y)
            .map(|p| (p.x, p.y, p.depth))
    })
}

/// Clear the vertex cache at a presented-frame boundary.
pub fn begin_frame() {
    CACHE.with(|c| c.borrow_mut().clear());
}

/// Number of cached vertices (diagnostics/tests).
pub fn len() -> usize {
    CACHE.with(|c| c.borrow().entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_sealed_lookups_preserve_subpixel_position() {
        begin_frame();
        record(100, 80, 100.25, 79.75, 120.0);
        let p = lookup(100, 80).unwrap();
        assert!((p.0 - 100.25).abs() < 1e-9);
        assert!((p.1 - 79.75).abs() < 1e-9);
        assert_eq!(p.2, 120.0);
        // Seal moves the corner two pixels right/down: keep the fraction.
        let p = lookup(102, 82).unwrap();
        assert!((p.0 - 102.25).abs() < 1e-9);
        assert!((p.1 - 81.75).abs() < 1e-9);
        assert!(lookup(150, 80).is_none());
        begin_frame();
        assert_eq!(len(), 0);
    }

    #[test]
    fn triangle_groups_match_all_three_corners_without_vertex_collisions() {
        begin_frame();
        // Two near-cell triangles share an integer corner key but sit at very
        // different depths; per-vertex lookup is ambiguous, group lookup is not.
        let a = Projected { ix: 100, iy: 80, x: 100.0, y: 80.0, depth: 40.0 };
        let b = Projected { ix: 140, iy: 80, x: 140.0, y: 80.0, depth: 60.0 };
        let c = Projected { ix: 100, iy: 120, x: 100.0, y: 120.0, depth: 90.0 };
        let d = Projected { ix: 140, iy: 120, x: 140.0, y: 120.0, depth: 300.0 };
        record(100, 80, 100.0, 80.0, 40.0);
        record(140, 80, 140.0, 80.0, 60.0);
        record(100, 120, 100.0, 120.0, 90.0);
        record(100, 80, 100.0, 80.0, 300.0);
        record_tri([a, b, c]);
        record_tri([Projected { ix: 100, iy: 80, ..a }, d, c]);
        let got = lookup_tri([(100, 80), (140, 80), (100, 120)]).unwrap();
        assert_eq!(got[0].depth, 40.0);
        assert_eq!(got[1].depth, 60.0);
        assert_eq!(got[2].depth, 90.0);
        begin_frame();
    }

    #[test]
    fn unsealed_quad_lookup_keeps_true_subpixel_position() {
        begin_frame();
        let q = [
            Projected { ix: 100, iy: 80, x: 100.25, y: 79.75, depth: 100.0 },
            Projected { ix: 140, iy: 80, x: 140.25, y: 79.75, depth: 110.0 },
            Projected { ix: 100, iy: 120, x: 100.25, y: 119.75, depth: 120.0 },
            Projected { ix: 140, iy: 120, x: 140.25, y: 119.75, depth: 130.0 },
        ];
        record_quad(q);
        // Post-seal keys shifted by a whole pixel still match the group, but
        // the PC renderer's unsealed lookup keeps the original subpixel float
        // instead of jumping by the seal delta.
        let keys = [(102, 82), (142, 82), (102, 122), (142, 122)];
        let raw = lookup_quad_unsealed(keys).unwrap();
        assert_eq!(raw[0].x, 100.25);
        assert_eq!(raw[0].y, 79.75);
        let patched = lookup_quad(keys).unwrap();
        assert_eq!(patched[0].x, 102.25);
        begin_frame();
    }

    #[test]
    fn saturated_screen_vertices_keep_depth_without_huge_subpixel_shift() {
        begin_frame();
        // Far outside the GTE rail: keep the integer key and true depth for
        // perspective mapping, but do not place the vertex outside the rail.
        record(100, 80, 500.0, -300.0, 240.0);
        let p = lookup(100, 80).unwrap();
        assert_eq!(p.0, 100.0);
        assert_eq!(p.1, 80.0);
        assert_eq!(p.2, 240.0);
        begin_frame();
    }
}
