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
}

impl Cache {
    fn new() -> Self {
        Self {
            entries: Vec::with_capacity(16384),
            exact: HashMap::with_capacity(16384),
            buckets: HashMap::with_capacity(4096),
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.exact.clear();
        for v in self.buckets.values_mut() {
            v.clear();
        }
        self.buckets.clear();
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
    // The GTE saturates screen coordinates (and clamps the divide near the
    // eye), so a few projections land far away from their integer SX/SY.
    // Those are never useful subpixel corrections and must not poison the
    // cache (they could otherwise be matched by an unrelated 2D HUD vertex).
    if (x - f64::from(ix)).abs() > 2.0 || (y - f64::from(iy)).abs() > 2.0 {
        return;
    }
    if depth <= 1.0 {
        return;
    }
    CACHE.with(|c| {
        c.borrow_mut().push(Projected {
            ix,
            iy,
            x,
            y,
            depth,
        })
    });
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
}
