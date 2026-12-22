//! The player's edits to the world: what differs from the seeded terrain.
//!
//! Edits are stored as disjoint axis-aligned boxes plus straight diagonal line
//! runs in world coordinates, one record per shape. A wall, floor, line or
//! cuboid that crosses chunk borders stays one record; a straight stair-step
//! diagonal of one block (horizontal or 3D) is also one record. The edit limit
//! is still exactly `CAP = 4096` records; the record encoding is 8 bytes (two
//! u32 words) plus one line flag byte per record.
//!
//! Records are grouped in RAM by dimension and sorted by home chunk (the
//! chunk holding the shape's start cell), then by start cell. Lookups use that
//! order to scan only home chunks whose shapes can reach the target.
//!
//! The card layout is VOXS v23. It keeps the chunk-grouped packed section
//! (single cells 3 B, x-runs 4 B, chunk-local boxes 5 B, world box 6 B) and
//! encodes a diagonal line in the 6 B world-box record with the top nibble of
//! its 24-bit payload set to 0xF. Older v15-v22 packed saves still load.
//!
//! Plain data with no dependencies, so the host tests include this file as it is.

/// Edit records (boxes) held at once. The limit must not change.
pub const CAP: usize = 4096;
/// Home chunks / protected chunks the store can name at once.
pub const CHUNKS: usize = 256;
const _: () = assert!(CHUNKS <= 1 + u8::MAX as usize);

/// The legacy card record sizes: a chunk header, then a record per cell.
pub const CHUNK_REC: usize = 7;
pub const EDIT_REC: usize = 3;
/// A chunk-local box record on the packed card: tag u16, block u8, max cell u16.
pub const BOX_REC: usize = 5;
/// A world-coordinate box/line record: tag u16, block u8, payload u24.
pub const WORLD_BOX_REC: usize = 6;
/// Top nibble of a world record's payload marking a diagonal line (v23).
const LINE_MARK: u32 = 0xF;
/// Number of straight diagonal directions a line can take (canonical order).
const LINE_DIRS: [(i32, i32, i32); 10] = [
    (1, 0, 1),
    (1, 0, -1),
    (1, 1, 0),
    (1, -1, 0),
    (1, 1, 1),
    (1, 1, -1),
    (1, -1, 1),
    (1, -1, -1),
    (0, 1, 1),
    (0, -1, 1),
];
/// Top bits of a packed record's cell tag: a run of cells, a local box, or a
/// world box (both bits set).
const RUN: u16 = 0x8000;
const BOX: u16 = 0x4000;
const WBOX: u16 = RUN | BOX;
/// Top bit of a chunk's record count: this chunk is protected from RESET CHUNK.
const PROTECTED: u16 = 0x8000;

/// World block coordinate range of a stored box. A 15-bit unsigned offset
/// from -16384 gives -16384..=16383; a box's max corner is clamped to 16383.
const WORLD_MIN: i32 = -16384;
const WORLD_MAX: i32 = 16383;
/// Largest extent (max - min) a box/line can hold on either horizontal axis.
const MAX_EXT: i32 = 127;

/// One decoded box or diagonal line. Coordinates are inclusive world block
/// cells; for a line `(x0,y0,z0)..(x1,y1,z1)` are its canonical endpoints.
#[derive(Copy, Clone)]
struct Rec {
    x0: i32,
    z0: i32,
    x1: i32,
    z1: i32,
    y0: i32,
    y1: i32,
    blk: u8,
    line: bool,
}

const EMPTY_REC: Rec = Rec {
    x0: 0,
    z0: 0,
    x1: 0,
    z1: 0,
    y0: 0,
    y1: 0,
    blk: 0,
    line: false,
};

pub struct Edits {
    // Two u32 words per record (8 B * CAP = 32 KiB). Fields:
    //   lo: x0 offset 15 | z0 offset 15 << 15 | y0 low 2 << 30
    //   hi: y0 high 4 | ex 7 << 4 | ez 7 << 11 | y1 6 << 18 | blk 8 << 24
    // x0/z0 are offset by -WORLD_MIN (-16384), ex/ez are extent 0..127.
    lo: [u32; CAP],
    hi: [u32; CAP],
    /// Per-record shape flag: 1 = diagonal line, 0 = axis-aligned box.
    line: [u8; CAP],
    // Records are ordered dim 0, dim 1, dim 2; dim is implicit from these
    // counts. Within a dimension they are sorted by the key
    // (home_cx, home_cz, x0, z0, y0).
    dim_n: [u16; 3],
    n: usize,
    /// Entries of `CAP` this load of the store may not use. Zero is all of it,
    /// so that an empty store stays all zeroes.
    pub held_back: usize,
    // Protected chunks (chunk coords, dim). Up to CHUNKS, linear scan.
    pcx: [i16; CHUNKS],
    pcz: [i16; CHUNKS],
    pdim: [u8; CHUNKS],
    pn: usize,
    /// Distinct home chunks (dim + chunk coords) currently holding boxes.
    nck: usize,
    /// Scratch 16x16x16 bit grid (x fastest, then z, then y) for the save/load
    /// AIR coalescing pass; only live while `compact_air` runs.
    scratch: [u8; 512],
}

#[inline]
fn encode(x: usize, y: usize, z: usize) -> u16 {
    ((y as u16) << 8) | ((z as u16) << 4) | x as u16
}

#[inline]
fn decode(c: u16) -> (usize, usize, usize) {
    (
        (c & 15) as usize,
        (c >> 8) as usize,
        ((c >> 4) & 15) as usize,
    )
}

#[inline]
fn line_step(r: &Rec) -> (i32, i32, i32) {
    (
        (r.x1 - r.x0).signum(),
        (r.y1 - r.y0).signum(),
        (r.z1 - r.z0).signum(),
    )
}

#[inline]
fn line_len(r: &Rec) -> usize {
    let dx = (r.x1 - r.x0).abs();
    let dy = (r.y1 - r.y0).abs();
    let dz = (r.z1 - r.z0).abs();
    dx.max(dy).max(dz) as usize + 1
}

#[inline]
fn line_dir_len(r: &Rec) -> (usize, i32) {
    let (sx, sy, sz) = line_step(r);
    let n = line_len(r) as i32;
    let mut i = 0;
    while i < LINE_DIRS.len() {
        if LINE_DIRS[i] == (sx, sy, sz) {
            return (i, n);
        }
        i += 1;
    }
    (0, n)
}

#[inline]
fn bbox(r: &Rec) -> (i32, i32, i32, i32) {
    (
        r.x0.min(r.x1),
        r.x0.max(r.x1),
        r.z0.min(r.z1),
        r.z0.max(r.z1),
    )
}

#[inline]
fn volume(r: &Rec) -> usize {
    if r.line {
        return line_len(r);
    }
    if r.x0 > r.x1 || r.y0 > r.y1 || r.z0 > r.z1 {
        return 0;
    }
    ((r.x1 - r.x0 + 1) as usize)
        * ((r.y1 - r.y0 + 1) as usize)
        * ((r.z1 - r.z0 + 1) as usize)
}

#[inline]
fn encodable(r: &Rec) -> bool {
    if r.line {
        let (sx, sy, sz) = line_step(r);
        let ax = (r.x1 - r.x0).abs();
        let ay = (r.y1 - r.y0).abs();
        let az = (r.z1 - r.z0).abs();
        let m = ax.max(ay).max(az);
        let nonzero = (sx != 0) as u8 + (sy != 0) as u8 + (sz != 0) as u8;
        if nonzero < 2 || m < 1 || m > MAX_EXT {
            return false;
        }
        if (ax != 0 && ax != m) || (ay != 0 && ay != m) || (az != 0 && az != m) {
            return false;
        }
        // Canonical endpoints: smaller x if x changes, else smaller z.
        if r.x0 != r.x1 {
            if r.x0 >= r.x1 {
                return false;
            }
        } else if r.z0 >= r.z1 {
            return false;
        }
        let mut found = false;
        let mut i = 0;
        while i < LINE_DIRS.len() {
            if LINE_DIRS[i] == (sx, sy, sz) {
                found = true;
                break;
            }
            i += 1;
        }
        if !found {
            return false;
        }
        let x0 = r.x0.min(r.x1);
        let x1 = r.x0.max(r.x1);
        let z0 = r.z0.min(r.z1);
        let z1 = r.z0.max(r.z1);
        return x0 >= WORLD_MIN
            && z0 >= WORLD_MIN
            && x1 <= WORLD_MAX
            && z1 <= WORLD_MAX
            && r.y0 >= 0
            && r.y0 < 64
            && r.y1 >= 0
            && r.y1 < 64;
    }
    r.x0 >= WORLD_MIN
        && r.z0 >= WORLD_MIN
        && r.x1 <= WORLD_MAX
        && r.z1 <= WORLD_MAX
        && r.x0 <= r.x1
        && r.z0 <= r.z1
        && r.x1 - r.x0 <= MAX_EXT
        && r.z1 - r.z0 <= MAX_EXT
        && r.y0 >= 0
        && r.y0 <= r.y1
        && r.y1 < 64
}

#[inline]
fn air_bit_idx(x: i32, y: i32, z: i32) -> usize {
    ((y as usize) * 256 + (z as usize) * 16 + x as usize) as usize
}

#[inline]
fn air_bit(g: &[u8; 512], x: i32, y: i32, z: i32) -> bool {
    let i = air_bit_idx(x, y, z);
    g[i >> 3] & (1u8 << (i & 7)) != 0
}

#[inline]
fn air_bit_set(g: &mut [u8; 512], x: i32, y: i32, z: i32) {
    let i = air_bit_idx(x, y, z);
    g[i >> 3] |= 1u8 << (i & 7);
}

#[inline]
fn air_bit_clear(g: &mut [u8; 512], x: i32, y: i32, z: i32) {
    let i = air_bit_idx(x, y, z);
    g[i >> 3] &= !(1u8 << (i & 7));
}

/// Is record `r` an AIR override wholly inside the 16x16x16 region at (rx,ry,rz)?
#[inline]
fn air_in_region(r: &Rec, rx: i32, ry: i32, rz: i32) -> bool {
    if r.blk != 0 {
        return false;
    }
    let xa = r.x0.min(r.x1);
    let xb = r.x0.max(r.x1);
    let ya = r.y0.min(r.y1);
    let yb = r.y0.max(r.y1);
    let za = r.z0.min(r.z1);
    let zb = r.z0.max(r.z1);
    xa >= rx && xb < rx + 16 && ya >= ry && yb < ry + 16 && za >= rz && zb < rz + 16
}

#[inline]
fn key(r: &Rec) -> (i32, i32, i32, i32, i32) {
    (r.x0 >> 4, r.z0 >> 4, r.x0, r.z0, r.y0)
}

#[inline]
fn same_home(r: &Rec, hcx: i32, hcz: i32) -> bool {
    (r.x0 >> 4) == hcx && (r.z0 >> 4) == hcz
}

#[inline]
fn contains(r: &Rec, x: i32, y: i32, z: i32) -> bool {
    if !r.line {
        return x >= r.x0 && x <= r.x1 && y >= r.y0 && y <= r.y1 && z >= r.z0 && z <= r.z1;
    }
    let (sx, sy, sz) = line_step(r);
    let m = (line_len(r) - 1) as i32;
    let t = if sx != 0 {
        (x - r.x0) * sx
    } else if sz != 0 {
        (z - r.z0) * sz
    } else {
        (y - r.y0) * sy
    };
    t >= 0
        && t <= m
        && x == r.x0 + sx * t
        && y == r.y0 + sy * t
        && z == r.z0 + sz * t
}

/// A cell on a diagonal line at step index `t`, or on a box (unused).
#[inline]
fn line_cell(r: &Rec, t: i32) -> (i32, i32, i32) {
    let (sx, sy, sz) = line_step(r);
    (r.x0 + sx * t, r.y0 + sy * t, r.z0 + sz * t)
}

/// A straight diagonal line of two cells, canonical by start (x then z).
#[inline]
fn line_from_cells(
    ax: i32,
    ay: i32,
    az: i32,
    bx: i32,
    by: i32,
    bz: i32,
    blk: u8,
) -> Option<Rec> {
    let (x0, y0, z0, x1, y1, z1) = if (ax, az) <= (bx, bz) {
        (ax, ay, az, bx, by, bz)
    } else {
        (bx, by, bz, ax, ay, az)
    };
    let r = Rec {
        x0,
        z0,
        x1,
        z1,
        y0,
        y1,
        blk,
        line: true,
    };
    if encodable(&r) {
        Some(r)
    } else {
        None
    }
}

/// Extend a diagonal line by one endpoint cell, if that cell is exactly one
/// step beyond either end and the result is encodable.
#[inline]
fn extend_line_with_cell(r: &Rec, x: i32, y: i32, z: i32, blk: u8) -> Option<Rec> {
    if !r.line || r.blk != blk {
        return None;
    }
    let (sx, sy, sz) = line_step(r);
    let u = if x == r.x0 - sx && y == r.y0 - sy && z == r.z0 - sz {
        Rec {
            x0: x,
            z0: z,
            x1: r.x1,
            z1: r.z1,
            y0: y,
            y1: r.y1,
            blk,
            line: true,
        }
    } else if x == r.x1 + sx && y == r.y1 + sy && z == r.z1 + sz {
        Rec {
            x0: r.x0,
            z0: r.z0,
            x1: x,
            z1: z,
            y0: r.y0,
            y1: y,
            blk,
            line: true,
        }
    } else {
        return None;
    };
    if encodable(&u) {
        Some(u)
    } else {
        None
    }
}

/// Merge two collinear adjacent lines of the same block and direction.
#[inline]
fn union_lines(a: &Rec, b: &Rec) -> Option<Rec> {
    if !a.line || !b.line || a.blk != b.blk || line_step(a) != line_step(b) {
        return None;
    }
    let (sx, _, _) = line_step(a);
    let (x0, y0, z0, x1, y1, z1) = if sx != 0 {
        if a.x0 <= b.x0 {
            (a.x0, a.y0, a.z0, b.x1, b.y1, b.z1)
        } else {
            (b.x0, b.y0, b.z0, a.x1, a.y1, a.z1)
        }
    } else if a.z0 <= b.z0 {
        (a.x0, a.y0, a.z0, b.x1, b.y1, b.z1)
    } else {
        (b.x0, b.y0, b.z0, a.x1, a.y1, a.z1)
    };
    let u = Rec {
        x0,
        z0,
        x1,
        z1,
        y0,
        y1,
        blk: a.blk,
        line: true,
    };
    if encodable(&u) && volume(&u) == volume(a) + volume(b) {
        Some(u)
    } else {
        None
    }
}

/// Do two stored shapes share any cell? Boxes and lines are both handled.
#[inline]
fn shapes_intersect(a: &Rec, b: &Rec) -> bool {
    let (ax0, ax1, az0, az1) = bbox(a);
    let (bx0, bx1, bz0, bz1) = bbox(b);
    let ay0 = a.y0.min(a.y1);
    let ay1 = a.y0.max(a.y1);
    let by0 = b.y0.min(b.y1);
    let by1 = b.y0.max(b.y1);
    if ax1 < bx0 || bx1 < ax0 || az1 < bz0 || bz1 < az0 || ay1 < by0 || by1 < ay0 {
        return false;
    }
    if a.line {
        let n = line_len(a) as i32;
        let mut t = 0;
        while t < n {
            let (x, y, z) = line_cell(a, t);
            if contains(b, x, y, z) {
                return true;
            }
            t += 1;
        }
        return false;
    }
    if b.line {
        let n = line_len(b) as i32;
        let mut t = 0;
        while t < n {
            let (x, y, z) = line_cell(b, t);
            if contains(a, x, y, z) {
                return true;
            }
            t += 1;
        }
        return false;
    }
    true
}

#[inline]
fn overlaps_chunk(r: &Rec, cx: i32, cz: i32) -> bool {
    let x0 = cx * 16;
    let z0 = cz * 16;
    if !r.line {
        return r.x1 >= x0 && r.x0 <= x0 + 15 && r.z1 >= z0 && r.z0 <= z0 + 15;
    }
    let (bx0, bx1, bz0, bz1) = bbox(r);
    if bx1 < x0 || bx0 > x0 + 15 || bz1 < z0 || bz0 > z0 + 15 {
        return false;
    }
    let n = line_len(r) as i32;
    let mut t = 0;
    while t < n {
        let (x, _, z) = line_cell(r, t);
        if x >= x0 && x <= x0 + 15 && z >= z0 && z <= z0 + 15 {
            return true;
        }
        t += 1;
    }
    false
}

/// Intersection of a shape with one chunk, or None.
#[inline]
fn clipped_to_chunk(r: &Rec, cx: i32, cz: i32) -> Option<Rec> {
    if r.line {
        let x0 = cx * 16;
        let z0 = cz * 16;
        let n = line_len(r) as i32;
        let (mut first, mut last) = (i32::MAX, -1);
        let mut t = 0;
        while t < n {
            let (x, _, z) = line_cell(r, t);
            if x >= x0 && x <= x0 + 15 && z >= z0 && z <= z0 + 15 {
                if first == i32::MAX {
                    first = t;
                }
                last = t;
            }
            t += 1;
        }
        if last < first {
            return None;
        }
        if first == last {
            let (x, y, z) = line_cell(r, first);
            return Some(Rec {
                x0: x,
                z0: z,
                x1: x,
                z1: z,
                y0: y,
                y1: y,
                blk: r.blk,
                line: false,
            });
        }
        let (x0s, y0s, z0s) = line_cell(r, first);
        let (x1s, y1s, z1s) = line_cell(r, last);
        return Some(Rec {
            x0: x0s,
            z0: z0s,
            x1: x1s,
            z1: z1s,
            y0: y0s,
            y1: y1s,
            blk: r.blk,
            line: true,
        });
    }
    let x0 = r.x0.max(cx * 16);
    let x1 = r.x1.min(cx * 16 + 15);
    let z0 = r.z0.max(cz * 16);
    let z1 = r.z1.min(cz * 16 + 15);
    if x0 > x1 || z0 > z1 {
        None
    } else {
        Some(Rec {
            x0,
            z0,
            x1,
            z1,
            y0: r.y0,
            y1: r.y1,
            blk: r.blk,
            line: false,
        })
    }
}

/// Append one straight line segment of `len` cells starting at (x,y,z) with
/// step (sx,sy,sz). A one-cell segment is stored as a box.
#[inline]
fn push_line_seg(
    out: &mut [Rec],
    n: &mut usize,
    x: i32,
    y: i32,
    z: i32,
    sx: i32,
    sy: i32,
    sz: i32,
    len: i32,
    blk: u8,
) {
    if len <= 0 {
        return;
    }
    if len == 1 {
        out[*n] = Rec {
            x0: x,
            z0: z,
            x1: x,
            z1: z,
            y0: y,
            y1: y,
            blk,
            line: false,
        };
    } else {
        out[*n] = Rec {
            x0: x,
            z0: z,
            x1: x + sx * (len - 1),
            z1: z + sz * (len - 1),
            y0: y,
            y1: y + sy * (len - 1),
            blk,
            line: true,
        };
    }
    *n += 1;
}

/// Partition `r` around one cell into at most six boxes (or two line pieces).
#[inline(never)]
#[optimize(size)]
fn split_around_rec(r: &Rec, x: i32, y: i32, z: i32, out: &mut [Rec; 6]) -> usize {
    if r.line {
        let n = line_len(r) as i32;
        let (sx, sy, sz) = line_step(r);
        let m = n - 1;
        let t = if sx != 0 {
            (x - r.x0) * sx
        } else if sz != 0 {
            (z - r.z0) * sz
        } else {
            (y - r.y0) * sy
        };
        let mut k = 0usize;
        if t > 0 {
            push_line_seg(out, &mut k, r.x0, r.y0, r.z0, sx, sy, sz, t, r.blk);
        }
        if t < m {
            let (px, py, pz) = line_cell(r, t + 1);
            push_line_seg(out, &mut k, px, py, pz, sx, sy, sz, m - t, r.blk);
        }
        return k;
    }
    let mut n = 0usize;
    let mut push = |xa: i32, ya: i32, za: i32, xb: i32, yb: i32, zb: i32| {
        if xa <= xb && ya <= yb && za <= zb {
            out[n] = Rec {
                x0: xa,
                z0: za,
                x1: xb,
                z1: zb,
                y0: ya,
                y1: yb,
                blk: r.blk,
                line: false,
            };
            n += 1;
        }
    };
    if x > r.x0 {
        push(r.x0, r.y0, r.z0, x - 1, r.y1, r.z1);
    }
    if x < r.x1 {
        push(x + 1, r.y0, r.z0, r.x1, r.y1, r.z1);
    }
    if y > r.y0 {
        push(x, r.y0, r.z0, x, y - 1, r.z1);
    }
    if y < r.y1 {
        push(x, y + 1, r.z0, x, r.y1, r.z1);
    }
    if z > r.z0 {
        push(x, y, r.z0, x, y, z - 1);
    }
    if z < r.z1 {
        push(x, y, z + 1, x, y, r.z1);
    }
    n
}

/// Partition `r` outside one chunk's x/z footprint. The result covers every
/// cell of `r` not inside the chunk, in at most four boxes (two line pieces).
#[inline(never)]
#[optimize(size)]
fn subtract_chunk(r: &Rec, cx: i32, cz: i32, out: &mut [Rec; 4]) -> usize {
    if r.line {
        let x0 = cx * 16;
        let z0 = cz * 16;
        let n = line_len(r) as i32;
        let (mut first, mut last) = (i32::MAX, -1);
        let mut t = 0;
        while t < n {
            let (x, _, z) = line_cell(r, t);
            if x >= x0 && x <= x0 + 15 && z >= z0 && z <= z0 + 15 {
                if first == i32::MAX {
                    first = t;
                }
                last = t;
            }
            t += 1;
        }
        let mut k = 0usize;
        if last < first {
            out[0] = *r;
            return 1;
        }
        let (sx, sy, sz) = line_step(r);
        if first > 0 {
            push_line_seg(out, &mut k, r.x0, r.y0, r.z0, sx, sy, sz, first, r.blk);
        }
        if last + 1 < n {
            let (px, py, pz) = line_cell(r, last + 1);
            push_line_seg(out, &mut k, px, py, pz, sx, sy, sz, n - 1 - last, r.blk);
        }
        return k;
    }
    let cx0 = cx * 16;
    let cx1 = cx0 + 15;
    let cz0 = cz * 16;
    let cz1 = cz0 + 15;
    let mut n = 0usize;
    let mut push = |xa: i32, za: i32, xb: i32, zb: i32| {
        if xa <= xb && za <= zb {
            out[n] = Rec {
                x0: xa,
                z0: za,
                x1: xb,
                z1: zb,
                y0: r.y0,
                y1: r.y1,
                blk: r.blk,
                line: false,
            };
            n += 1;
        }
    };
    let lx1 = r.x1.min(cx0 - 1);
    if r.x0 <= lx1 {
        push(r.x0, r.z0, lx1, r.z1);
    }
    let rx0 = r.x0.max(cx1 + 1);
    if rx0 <= r.x1 {
        push(rx0, r.z0, r.x1, r.z1);
    }
    let mx0 = r.x0.max(cx0);
    let mx1 = r.x1.min(cx1);
    if mx0 <= mx1 {
        let lz1 = r.z1.min(cz0 - 1);
        if r.z0 <= lz1 {
            push(mx0, r.z0, mx1, lz1);
        }
        let hz0 = r.z0.max(cz1 + 1);
        if hz0 <= r.z1 {
            push(mx0, hz0, mx1, r.z1);
        }
    }
    n
}

impl Edits {
    pub const fn new() -> Self {
        Self {
            lo: [0; CAP],
            hi: [0; CAP],
            line: [0; CAP],
            dim_n: [0; 3],
            n: 0,
            held_back: 0,
            pcx: [0; CHUNKS],
            pcz: [0; CHUNKS],
            pdim: [0; CHUNKS],
            pn: 0,
            nck: 0,
            scratch: [0; 512],
        }
    }

    pub fn clear(&mut self) {
        self.n = 0;
        self.dim_n = [0; 3];
        self.pn = 0;
        self.nck = 0;
    }

    /// Storage records in use.
    pub fn len(&self) -> usize {
        self.n
    }

    /// Storage records that can still be added.
    pub fn room(&self) -> usize {
        (CAP - self.held_back).saturating_sub(self.n)
    }

    /// Distinct home chunks holding boxes.
    pub fn chunks(&self) -> usize {
        self.nck
    }

    #[inline]
    fn dim_start(&self, dim: u8) -> usize {
        match dim {
            0 => 0,
            1 => self.dim_n[0] as usize,
            2 => self.dim_n[0] as usize + self.dim_n[1] as usize,
            _ => self.n,
        }
    }

    #[inline]
    fn dim_end(&self, dim: u8) -> usize {
        if (dim as usize) < 3 {
            self.dim_start(dim) + self.dim_n[dim as usize] as usize
        } else {
            self.dim_start(dim)
        }
    }

    #[inline]
    fn get_rec(&self, i: usize) -> Rec {
        let a = self.lo[i];
        let b = self.hi[i];
        let x0 = (a & 0x7FFF) as i32 + WORLD_MIN;
        let z0 = ((a >> 15) & 0x7FFF) as i32 + WORLD_MIN;
        let y0 = (((a >> 30) & 3) | ((b & 0xF) << 2)) as i32;
        let blk = (b >> 24) as u8;
        if self.line[i] != 0 {
            let dir = ((b >> 4) & 0xF) as usize;
            let len = (((b >> 8) & 0x7F) as i32) + 2;
            let (sx, sy, sz) = if dir < LINE_DIRS.len() {
                LINE_DIRS[dir]
            } else {
                (1, 0, 0)
            };
            Rec {
                x0,
                z0,
                x1: x0 + sx * (len - 1),
                z1: z0 + sz * (len - 1),
                y0,
                y1: y0 + sy * (len - 1),
                blk,
                line: true,
            }
        } else {
            let ex = ((b >> 4) & 0x7F) as i32;
            let ez = ((b >> 11) & 0x7F) as i32;
            let y1 = ((b >> 18) & 0x3F) as i32;
            Rec {
                x0,
                z0,
                x1: x0 + ex,
                z1: z0 + ez,
                y0,
                y1,
                blk,
                line: false,
            }
        }
    }

    #[inline]
    fn put_rec(&mut self, i: usize, r: &Rec) {
        let xoff = (r.x0 - WORLD_MIN) as u32;
        let zoff = (r.z0 - WORLD_MIN) as u32;
        let y0 = r.y0 as u32;
        let lo = (xoff & 0x7FFF) | ((zoff & 0x7FFF) << 15) | ((y0 & 3) << 30);
        self.lo[i] = lo;
        if r.line {
            let (dir, len) = line_dir_len(r);
            self.hi[i] = ((y0 >> 2) & 0xF)
                | ((dir as u32 & 0xF) << 4)
                | (((len - 2) as u32 & 0x7F) << 8)
                | ((r.blk as u32) << 24);
            self.line[i] = 1;
        } else {
            let ex = (r.x1 - r.x0) as u32;
            let ez = (r.z1 - r.z0) as u32;
            let y1 = r.y1 as u32;
            self.hi[i] = ((y0 >> 2) & 0xF)
                | ((ex & 0x7F) << 4)
                | ((ez & 0x7F) << 11)
                | ((y1 & 0x3F) << 18)
                | ((r.blk as u32) << 24);
            self.line[i] = 0;
        }
    }

    /// First record in `dim` whose (home_cx, home_cz) is >= (hcx, hcz).
    fn lower_bound_home(&self, dim: u8, hcx: i32, hcz: i32) -> usize {
        let mut a = self.dim_start(dim);
        let mut b = self.dim_end(dim);
        while a < b {
            let m = (a + b) / 2;
            let r = self.get_rec(m);
            let h = (r.x0 >> 4, r.z0 >> 4);
            if h < (hcx, hcz) {
                a = m + 1;
            } else {
                b = m;
            }
        }
        a
    }

    fn lower_bound_rec(&self, dim: u8, r: &Rec) -> usize {
        let mut a = self.dim_start(dim);
        let mut b = self.dim_end(dim);
        let k = key(r);
        while a < b {
            let m = (a + b) / 2;
            if key(&self.get_rec(m)) < k {
                a = m + 1;
            } else {
                b = m;
            }
        }
        a
    }

    fn home_exists_other(&self, dim: u8, hcx: i32, hcz: i32, exclude: Option<usize>) -> bool {
        let end = self.dim_end(dim);
        let mut i = self.lower_bound_home(dim, hcx, hcz);
        while i < end {
            let r = self.get_rec(i);
            if (r.x0 >> 4) != hcx || (r.z0 >> 4) != hcz {
                return false;
            }
            if Some(i) != exclude {
                return true;
            }
            i += 1;
        }
        false
    }

    #[inline]
    fn home_exists(&self, dim: u8, hcx: i32, hcz: i32) -> bool {
        self.home_exists_other(dim, hcx, hcz, None)
    }

    fn add_protected_loaded(&mut self, dim: u8, cx: i32, cz: i32) -> bool {
        if self.is_protected(dim, cx, cz) {
            return true;
        }
        if self.pn >= CHUNKS {
            return false;
        }
        let i = self.pn;
        self.pcx[i] = cx as i16;
        self.pcz[i] = cz as i16;
        self.pdim[i] = dim;
        self.pn += 1;
        true
    }

    fn remove_protected(&mut self, dim: u8, cx: i32, cz: i32) {
        let mut i = 0;
        while i < self.pn {
            if self.pdim[i] == dim
                && self.pcx[i] as i32 == cx
                && self.pcz[i] as i32 == cz
            {
                let last = self.pn - 1;
                self.pcx[i] = self.pcx[last];
                self.pcz[i] = self.pcz[last];
                self.pdim[i] = self.pdim[last];
                self.pn = last;
                return;
            }
            i += 1;
        }
    }

    fn protected_only_count(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0;
        while i < self.pn {
            if !self.home_exists(self.pdim[i], self.pcx[i] as i32, self.pcz[i] as i32) {
                n += 1;
            }
            i += 1;
        }
        n
    }

    fn header_count(&self) -> usize {
        self.nck + self.protected_only_count()
    }

    /// Would removing `remove` (one record in `dim`) and inserting `adds`
    /// fit both the 4096-record table and the 256-header card limit?
    fn placement_fits(&self, dim: u8, remove: Option<usize>, adds: &[Rec]) -> bool {
        let mut i = 0;
        while i < adds.len() {
            if !encodable(&adds[i]) {
                return false;
            }
            i += 1;
        }
        let freed = if remove.is_some() { 1 } else { 0 };
        if self.room() + freed < adds.len() {
            return false;
        }
        if self.nck + self.pn + adds.len() <= CHUNKS {
            return true;
        }
        let mut nck_after = self.nck;
        if let Some(pos) = remove {
            let old = self.get_rec(pos);
            if !self.home_exists_other(dim, old.x0 >> 4, old.z0 >> 4, Some(pos)) {
                nck_after -= 1;
            }
        }
        let mut new_keys = [(0i32, 0i32); 8];
        let mut nnew = 0usize;
        i = 0;
        while i < adds.len() {
            let k = (adds[i].x0 >> 4, adds[i].z0 >> 4);
            let mut dup = false;
            let mut j = 0;
            while j < nnew {
                if new_keys[j] == k {
                    dup = true;
                    break;
                }
                j += 1;
            }
            if !dup && !self.home_exists_other(dim, k.0, k.1, remove) {
                if nnew < new_keys.len() {
                    new_keys[nnew] = k;
                    nnew += 1;
                }
                nck_after += 1;
            }
            i += 1;
        }
        if nck_after > CHUNKS {
            return false;
        }
        let mut prot_only = 0usize;
        i = 0;
        while i < self.pn {
            let pd = self.pdim[i];
            let px = self.pcx[i] as i32;
            let pz = self.pcz[i] as i32;
            let mut is_home = false;
            let mut j = 0;
            while j < nnew {
                if pd == dim && new_keys[j] == (px, pz) {
                    is_home = true;
                    break;
                }
                j += 1;
            }
            if !is_home {
                let excl = if pd == dim { remove } else { None };
                is_home = self.home_exists_other(pd, px, pz, excl);
            }
            if !is_home {
                prot_only += 1;
            }
            i += 1;
        }
        nck_after + prot_only <= CHUNKS
    }

    fn insert_raw(&mut self, dim: u8, pos: usize, r: &Rec) {
        let start = self.dim_start(dim);
        let end = self.dim_end(dim);
        let hcx = r.x0 >> 4;
        let hcz = r.z0 >> 4;
        let dup = (pos > start && same_home(&self.get_rec(pos - 1), hcx, hcz))
            || (pos < end && same_home(&self.get_rec(pos), hcx, hcz));
        if !dup {
            self.nck += 1;
        }
        let n = self.n;
        if pos < n {
            self.lo.copy_within(pos..n, pos + 1);
            self.hi.copy_within(pos..n, pos + 1);
            self.line.copy_within(pos..n, pos + 1);
        }
        self.put_rec(pos, r);
        self.n = n + 1;
        self.dim_n[dim as usize] += 1;
    }

    fn remove_raw(&mut self, dim: u8, pos: usize) {
        let start = self.dim_start(dim);
        let end = self.dim_end(dim);
        let r = self.get_rec(pos);
        let hcx = r.x0 >> 4;
        let hcz = r.z0 >> 4;
        let prev_same = pos > start && same_home(&self.get_rec(pos - 1), hcx, hcz);
        let next_same = pos + 1 < end && same_home(&self.get_rec(pos + 1), hcx, hcz);
        if !prev_same && !next_same {
            self.nck -= 1;
        }
        let n = self.n;
        if pos + 1 < n {
            self.lo.copy_within(pos + 1..n, pos);
            self.hi.copy_within(pos + 1..n, pos);
            self.line.copy_within(pos + 1..n, pos);
        }
        self.line[n - 1] = 0;
        self.n = n - 1;
        self.dim_n[dim as usize] -= 1;
    }

    fn insert_sorted(&mut self, dim: u8, r: &Rec) -> usize {
        let pos = self.lower_bound_rec(dim, r);
        self.insert_raw(dim, pos, r);
        pos
    }

    /// Find the box or line covering a cell. Home chunks are only searched
    /// where a shape of extent at most MAX_EXT could have its start corner.
    fn find_box_idx(&self, dim: u8, x: i32, y: i32, z: i32) -> Option<usize> {
        if !(0..64).contains(&y) || x < WORLD_MIN || x > WORLD_MAX || z < WORLD_MIN || z > WORLD_MAX {
            return None;
        }
        let cx = x >> 4;
        let lo_hcx = (x - MAX_EXT) >> 4;
        let lo_hcz = (z - MAX_EXT) >> 4;
        // A line may start in a higher z chunk and run toward -z (canonical
        // start is smaller x first, so z can be either end).
        let hi_hcz = (z + MAX_EXT) >> 4;
        let end = self.dim_end(dim);
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > hi_hcz {
                    break;
                }
                if contains(&r, x, y, z) {
                    return Some(i);
                }
                i += 1;
            }
            hcx += 1;
        }
        None
    }

    /// Merge record `idx` with any adjacent same-block box or collinear line
    /// whose union is one shape. Also joins a lone cell diagonally to a line.
    #[inline(never)]
    #[optimize(size)]
    fn merge_at(&mut self, dim: u8, mut idx: usize) -> usize {
        loop {
            let r = self.get_rec(idx);
            let mut found: Option<(usize, Rec)> = None;
            if r.line {
                let (sx, sy, sz) = line_step(&r);
                let ends = [
                    (r.x0 - sx, r.y0 - sy, r.z0 - sz),
                    (r.x1 + sx, r.y1 + sy, r.z1 + sz),
                ];
                let mut d = 0;
                while d < 2 && found.is_none() {
                    let (fx, fy, fz) = ends[d];
                    d += 1;
                    if !(0..64).contains(&fy) {
                        continue;
                    }
                    let Some(j) = self.find_box_idx(dim, fx, fy, fz) else {
                        continue;
                    };
                    if j == idx {
                        continue;
                    }
                    let o = self.get_rec(j);
                    if o.blk != r.blk {
                        continue;
                    }
                    let u = if o.line {
                        union_lines(&r, &o)
                    } else if volume(&o) == 1 {
                        extend_line_with_cell(&r, o.x0, o.y0, o.z0, r.blk)
                    } else {
                        None
                    };
                    if let Some(u) = u {
                        found = Some((j, u));
                    }
                }
            } else {
                let faces = [
                    (r.x1 + 1, r.y0, r.z0),
                    (r.x0 - 1, r.y0, r.z0),
                    (r.x0, r.y1 + 1, r.z0),
                    (r.x0, r.y0 - 1, r.z0),
                    (r.x0, r.y0, r.z1 + 1),
                    (r.x0, r.y0, r.z0 - 1),
                ];
                let mut d = 0;
                while d < 6 {
                    let (fx, fy, fz) = faces[d];
                    d += 1;
                    if let Some(j) = self.find_box_idx(dim, fx, fy, fz) {
                        if j == idx {
                            continue;
                        }
                        let o = self.get_rec(j);
                        if o.line || o.blk != r.blk {
                            continue;
                        }
                        let u = Rec {
                            x0: r.x0.min(o.x0),
                            z0: r.z0.min(o.z0),
                            x1: r.x1.max(o.x1),
                            z1: r.z1.max(o.z1),
                            y0: r.y0.min(o.y0),
                            y1: r.y1.max(o.y1),
                            blk: r.blk,
                            line: false,
                        };
                        if !encodable(&u) || volume(&u) != volume(&r) + volume(&o) {
                            continue;
                        }
                        found = Some((j, u));
                        break;
                    }
                }
                // A lone cell joins a diagonal line (or another lone cell)
                // into a line, so a diagonal built cell by cell is one edit.
                if found.is_none() && volume(&r) == 1 {
                    let (cx, cy, cz) = (r.x0, r.y0, r.z0);
                    let mut dx = -1;
                    while dx <= 1 && found.is_none() {
                        let mut dy = -1;
                        while dy <= 1 && found.is_none() {
                            let mut dz = -1;
                            while dz <= 1 && found.is_none() {
                                let nz = (dx != 0) as u8 + (dy != 0) as u8 + (dz != 0) as u8;
                                if nz >= 2 {
                                    let nx = cx + dx;
                                    let ny = cy + dy;
                                    let nzc = cz + dz;
                                    if (0..64).contains(&ny) {
                                        if let Some(j) = self.find_box_idx(dim, nx, ny, nzc) {
                                            if j != idx {
                                                let o = self.get_rec(j);
                                                if o.blk == r.blk {
                                                    let u = if o.line {
                                                        extend_line_with_cell(&o, cx, cy, cz, r.blk)
                                                    } else if volume(&o) == 1 {
                                                        line_from_cells(cx, cy, cz, o.x0, o.y0, o.z0, r.blk)
                                                    } else {
                                                        None
                                                    };
                                                    if let Some(u) = u {
                                                        found = Some((j, u));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                dz += 1;
                            }
                            dy += 1;
                        }
                        dx += 1;
                    }
                }
            }
            let Some((j, u)) = found else {
                return idx;
            };
            let (lo, hi) = (idx.min(j), idx.max(j));
            self.remove_raw(dim, hi);
            self.remove_raw(dim, lo);
            idx = self.insert_sorted(dim, &u);
        }
    }

    /// Extend an existing diagonal line (or turn a diagonally adjacent lone
    /// cell into a line) by one cell without needing a free record slot.
    #[inline(never)]
    #[optimize(size)]
    fn try_grow_line(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) -> bool {
        let mut dx = -1;
        while dx <= 1 {
            let mut dy = -1;
            while dy <= 1 {
                let mut dz = -1;
                while dz <= 1 {
                    let nz = (dx != 0) as u8 + (dy != 0) as u8 + (dz != 0) as u8;
                    if nz >= 2 {
                        let nx = x + dx;
                        let ny = y + dy;
                        let nzc = z + dz;
                        if (0..64).contains(&ny) {
                            if let Some(pos) = self.find_box_idx(dim, nx, ny, nzc) {
                                let o = self.get_rec(pos);
                                if o.blk == b {
                                    let cand = if o.line {
                                        extend_line_with_cell(&o, x, y, z, b)
                                    } else if volume(&o) == 1 {
                                        line_from_cells(x, y, z, o.x0, o.y0, o.z0, b)
                                    } else {
                                        None
                                    };
                                    if let Some(u) = cand {
                                        if self.placement_fits(dim, Some(pos), &[u]) {
                                            self.remove_raw(dim, pos);
                                            let at = self.insert_sorted(dim, &u);
                                            let _ = self.merge_at(dim, at);
                                            return true;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    dz += 1;
                }
                dy += 1;
            }
            dx += 1;
        }
        false
    }

    /// Grow an existing same-block box by one adjacent cell, when their union
    /// is still a box. Needs no new record.
    #[inline(never)]
    #[optimize(size)]
    fn try_grow_box(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) -> bool {
        let dirs: [(i32, i32, i32); 6] = [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 1, 0),
            (0, -1, 0),
            (0, 0, 1),
            (0, 0, -1),
        ];
        let mut d = 0;
        while d < 6 {
            let (dx, dy, dz) = dirs[d];
            d += 1;
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !(0..64).contains(&ny) {
                continue;
            }
            let Some(pos) = self.find_box_idx(dim, nx, ny, nz) else {
                continue;
            };
            let r = self.get_rec(pos);
            if r.line || r.blk != b {
                continue;
            }
            let u = Rec {
                x0: r.x0.min(x),
                z0: r.z0.min(z),
                x1: r.x1.max(x),
                z1: r.z1.max(z),
                y0: r.y0.min(y),
                y1: r.y1.max(y),
                blk: b,
                line: false,
            };
            if !encodable(&u) || volume(&u) != volume(&r) + 1 {
                continue;
            }
            if !self.placement_fits(dim, Some(pos), &[u]) {
                continue;
            }
            self.remove_raw(dim, pos);
            let at = self.insert_sorted(dim, &u);
            let _ = self.merge_at(dim, at);
            return true;
        }
        false
    }

    /// Would an edit at this cell fit? A cell inside a multi-cell box may need
    /// up to six slots to split that box around the new block.
    #[inline(never)]
    #[optimize(size)]
    pub fn has_room_for(&self, dim: u8, x: i32, y: i32, z: i32) -> bool {
        let Some(pos) = self.find_box_idx(dim, x, y, z) else {
            return self.room() > 0;
        };
        let r = self.get_rec(pos);
        let mut pieces = [EMPTY_REC; 6];
        let np = split_around_rec(&r, x, y, z, &mut pieces);
        let cell = Rec {
            x0: x,
            z0: z,
            x1: x,
            z1: z,
            y0: y,
            y1: y,
            blk: r.blk,
            line: false,
        };
        let mut adds = [EMPTY_REC; 7];
        let mut i = 0;
        while i < np {
            adds[i] = pieces[i];
            i += 1;
        }
        adds[np] = cell;
        self.placement_fits(dim, Some(pos), &adds[..np + 1])
    }

    /// Record that the cell at (x, y, z) in `dim` now holds `b`. False when the
    /// store needs more slots than it has room for (an edit that needs no new
    /// slot always updates).
    #[inline(never)]
    #[optimize(size)]
    pub fn record(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) -> bool {
        if dim > 2 {
            return false;
        }
        if !(0..64).contains(&y) {
            return true;
        }
        if x < WORLD_MIN || x > WORLD_MAX || z < WORLD_MIN || z > WORLD_MAX {
            return false;
        }
        if let Some(pos) = self.find_box_idx(dim, x, y, z) {
            let r = self.get_rec(pos);
            if r.blk == b {
                return true;
            }
            let mut pieces = [EMPTY_REC; 6];
            let np = split_around_rec(&r, x, y, z, &mut pieces);
            let cell = Rec {
                x0: x,
                z0: z,
                x1: x,
                z1: z,
                y0: y,
                y1: y,
                blk: b,
                line: false,
            };
            let mut adds = [EMPTY_REC; 7];
            let mut i = 0;
            while i < np {
                adds[i] = pieces[i];
                i += 1;
            }
            adds[np] = cell;
            if !self.placement_fits(dim, Some(pos), &adds[..np + 1]) {
                return false;
            }
            self.remove_raw(dim, pos);
            i = 0;
            while i < np {
                self.insert_sorted(dim, &adds[i]);
                i += 1;
            }
            let at = self.insert_sorted(dim, &cell);
            let _ = self.merge_at(dim, at);
            return true;
        }
        if self.try_grow_box(dim, x, y, z, b) {
            return true;
        }
        if self.try_grow_line(dim, x, y, z, b) {
            return true;
        }
        let cell = Rec {
            x0: x,
            z0: z,
            x1: x,
            z1: z,
            y0: y,
            y1: y,
            blk: b,
            line: false,
        };
        if !self.placement_fits(dim, None, &[cell]) {
            return false;
        }
        // try_grow_box / try_grow_line already checked every face and
        // diagonal neighbour that could merge with this lone cell.
        let _ = self.insert_sorted(dim, &cell);
        true
    }

    /// `split` is kept as a small compatibility helper: world cell -> chunk
    /// coords and the legacy local cell index.
    pub fn split(x: i32, y: i32, z: i32) -> (i32, i32, u16) {
        let (cx, cz) = (x >> 4, z >> 4);
        let (lx, lz) = ((x & 15) as u16, (z & 15) as u16);
        (cx, cz, ((y as u16) << 8) | (lz << 4) | lx)
    }

    /// The edit at a position, if there is one.
    #[inline(never)]
    #[optimize(size)]
    pub fn get(&self, dim: u8, x: i32, y: i32, z: i32) -> Option<u8> {
        self.find_box_idx(dim, x, y, z).map(|i| self.get_rec(i).blk)
    }
    /// Reconcile one chunk's saved edits with the freshly generated chunk.
    /// Only cells inside (cx, cz) are checked; parts of a cross-chunk box
    /// outside the chunk are untouched. Returns the number of cells dropped.
    #[inline(never)]
    #[optimize(size)]
    pub fn sync_chunk<F: FnMut(u16, u8) -> bool>(
        &mut self,
        dim: u8,
        cx: i32,
        cz: i32,
        mut keep: F,
    ) -> usize {
        let mut dropped = 0usize;
        let mut i = self.dim_start(dim);
        while i < self.dim_end(dim) {
            let r = self.get_rec(i);
            if !overlaps_chunk(&r, cx, cz) {
                i += 1;
                continue;
            }
            let Some(c) = clipped_to_chunk(&r, cx, cz) else {
                i += 1;
                continue;
            };
            let total = volume(&c);
            let mut matched = 0usize;
            let mut first: Option<(i32, i32, i32)> = None;
            if c.line {
                let n = line_len(&c) as i32;
                let mut t = 0;
                while t < n {
                    let (x, y, z) = line_cell(&c, t);
                    let lx = (x - cx * 16) as usize;
                    let lz = (z - cz * 16) as usize;
                    let idx = encode(lx, y as usize, lz);
                    if !keep(idx, r.blk) {
                        matched += 1;
                        if first.is_none() {
                            first = Some((x, y, z));
                        }
                    }
                    t += 1;
                }
            } else {
                let mut y = c.y0;
                while y <= c.y1 {
                    let mut z = c.z0;
                    while z <= c.z1 {
                        let mut x = c.x0;
                        while x <= c.x1 {
                            let lx = (x - cx * 16) as usize;
                            let lz = (z - cz * 16) as usize;
                            let idx = encode(lx, y as usize, lz);
                            if !keep(idx, r.blk) {
                                matched += 1;
                                if first.is_none() {
                                    first = Some((x, y, z));
                                }
                            }
                            x += 1;
                        }
                        z += 1;
                    }
                    y += 1;
                }
            }
            if matched == 0 {
                i += 1;
                continue;
            }
            if matched == total {
                let mut pieces = [EMPTY_REC; 4];
                let np = subtract_chunk(&r, cx, cz, &mut pieces);
                if !self.placement_fits(dim, Some(i), &pieces[..np]) {
                    i += 1;
                    continue;
                }
                self.remove_raw(dim, i);
                let mut k = 0;
                while k < np {
                    self.insert_sorted(dim, &pieces[k]);
                    k += 1;
                }
                dropped += total;
                continue;
            }
            let (dx, dy, dz) = first.unwrap();
            let mut pieces = [EMPTY_REC; 6];
            let np = split_around_rec(&r, dx, dy, dz, &mut pieces);
            if !self.placement_fits(dim, Some(i), &pieces[..np]) {
                i += 1;
                continue;
            }
            self.remove_raw(dim, i);
            let mut k = 0;
            while k < np {
                self.insert_sorted(dim, &pieces[k]);
                k += 1;
            }
            dropped += 1;
        }
        if !self.chunk_has_edits(dim, cx, cz) {
            self.remove_protected(dim, cx, cz);
        }
        dropped
    }

    fn chunk_has_edits(&self, dim: u8, cx: i32, cz: i32) -> bool {
        let end = self.dim_end(dim);
        let lo_hcx = (cx * 16 - MAX_EXT) >> 4;
        let lo_hcz = (cz * 16 - MAX_EXT) >> 4;
        let hi_hcz = (cz * 16 + 15 + MAX_EXT) >> 4;
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > hi_hcz {
                    break;
                }
                if overlaps_chunk(&r, cx, cz) {
                    return true;
                }
                i += 1;
            }
            hcx += 1;
        }
        false
    }

    /// Edit records intersecting one chunk.
    pub fn count_chunk(&self, dim: u8, cx: i32, cz: i32) -> usize {
        let mut n = 0usize;
        let end = self.dim_end(dim);
        let lo_hcx = (cx * 16 - MAX_EXT) >> 4;
        let lo_hcz = (cz * 16 - MAX_EXT) >> 4;
        let hi_hcz = (cz * 16 + 15 + MAX_EXT) >> 4;
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > hi_hcz {
                    break;
                }
                if overlaps_chunk(&r, cx, cz) {
                    n += 1;
                }
                i += 1;
            }
            hcx += 1;
        }
        n
    }

    /// Is this chunk protected from RESET CHUNK?
    #[inline(never)]
    #[optimize(size)]
    pub fn is_protected(&self, dim: u8, cx: i32, cz: i32) -> bool {
        let mut i = 0;
        while i < self.pn {
            if self.pdim[i] == dim
                && self.pcx[i] as i32 == cx
                && self.pcz[i] as i32 == cz
            {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Set or clear the protection flag on a chunk that has edits in the store.
    #[inline(never)]
    #[optimize(size)]
    pub fn set_protected(&mut self, dim: u8, cx: i32, cz: i32, protect: bool) -> bool {
        if !self.chunk_has_edits(dim, cx, cz) {
            return false;
        }
        if !protect {
            self.remove_protected(dim, cx, cz);
            return true;
        }
        if self.is_protected(dim, cx, cz) {
            return true;
        }
        if self.pn >= CHUNKS {
            return false;
        }
        if !self.home_exists(dim, cx, cz) && self.header_count() >= CHUNKS {
            return false;
        }
        self.add_protected_loaded(dim, cx, cz)
    }

    fn max_new_piece_homes() -> usize {
        24
    }

    /// Remove every edit cell inside one chunk and return how many cells were
    /// removed. Cross-chunk boxes are clipped to the rest of their shape. If
    /// the split cannot fit in 4096 records / 256 headers, nothing changes.
    #[inline(never)]
    #[optimize(size)]
    pub fn clear_chunk(&mut self, dim: u8, cx: i32, cz: i32) -> usize {
        let mut final_n = self.n;
        let mut removed_cells = 0usize;
        let mut new_keys = [(0i32, 0i32); 24];
        let mut nnew = 0usize;
        let mut i = self.dim_start(dim);
        while i < self.dim_end(dim) {
            let r = self.get_rec(i);
            if !overlaps_chunk(&r, cx, cz) {
                i += 1;
                continue;
            }
            let Some(c) = clipped_to_chunk(&r, cx, cz) else {
                i += 1;
                continue;
            };
            removed_cells += volume(&c);
            let mut pieces = [EMPTY_REC; 4];
            let np = subtract_chunk(&r, cx, cz, &mut pieces);
            final_n += np;
            final_n -= 1;
            let mut k = 0;
            while k < np {
                let p = &pieces[k];
                let key = (p.x0 >> 4, p.z0 >> 4);
                let known = self.home_exists(dim, key.0, key.1)
                    || self.is_protected(dim, key.0, key.1);
                if !known {
                    let mut dup = false;
                    let mut j = 0;
                    while j < nnew {
                        if new_keys[j] == key {
                            dup = true;
                            break;
                        }
                        j += 1;
                    }
                    if !dup && nnew < new_keys.len() {
                        new_keys[nnew] = key;
                        nnew += 1;
                    }
                }
                k += 1;
            }
            i += 1;
        }
        if removed_cells == 0 {
            return 0;
        }
        let cap = CAP - self.held_back;
        if final_n > cap {
            return 0;
        }
        if self.header_count() + nnew > CHUNKS {
            return 0;
        }
        let mut i = self.dim_start(dim);
        let mut removed = 0usize;
        while i < self.dim_end(dim) {
            let r = self.get_rec(i);
            if !overlaps_chunk(&r, cx, cz) {
                i += 1;
                continue;
            }
            let Some(c) = clipped_to_chunk(&r, cx, cz) else {
                i += 1;
                continue;
            };
            removed += volume(&c);
            let mut pieces = [EMPTY_REC; 4];
            let np = subtract_chunk(&r, cx, cz, &mut pieces);
            self.remove_raw(dim, i);
            let mut k = 0;
            while k < np {
                self.insert_sorted(dim, &pieces[k]);
                k += 1;
            }
        }
        if !self.chunk_has_edits(dim, cx, cz) {
            self.remove_protected(dim, cx, cz);
        }
        removed
    }

    /// Call `f(local x, y, z, block)` for each cell a chunk's boxes cover.
    #[inline(never)]
    #[optimize(size)]
    pub fn for_chunk<F: FnMut(usize, usize, usize, u8)>(
        &self,
        dim: u8,
        cx: i32,
        cz: i32,
        mut f: F,
    ) {
        let end = self.dim_end(dim);
        let lo_hcx = (cx * 16 - MAX_EXT) >> 4;
        let lo_hcz = (cz * 16 - MAX_EXT) >> 4;
        let hi_hcz = (cz * 16 + 15 + MAX_EXT) >> 4;
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > hi_hcz {
                    break;
                }
                if let Some(c) = clipped_to_chunk(&r, cx, cz) {
                    if c.line {
                        let n = line_len(&c) as i32;
                        let mut t = 0;
                        while t < n {
                            let (x, y, z) = line_cell(&c, t);
                            f(
                                (x - cx * 16) as usize,
                                y as usize,
                                (z - cz * 16) as usize,
                                r.blk,
                            );
                            t += 1;
                        }
                    } else {
                        let mut y = c.y0;
                        while y <= c.y1 {
                            let mut z = c.z0;
                            while z <= c.z1 {
                                let mut x = c.x0;
                                while x <= c.x1 {
                                    f(
                                        (x - cx * 16) as usize,
                                        y as usize,
                                        (z - cz * 16) as usize,
                                        r.blk,
                                    );
                                    x += 1;
                                }
                                z += 1;
                            }
                            y += 1;
                        }
                    }
                }
                i += 1;
            }
            hcx += 1;
        }
    }

    /// The card's old chunk walk: `f(dim, home chunk x, home chunk z, boxes)`
    /// and `g(min local cell index, block)` for each box in the home chunk.
    #[inline(never)]
    #[optimize(size)]
    pub fn for_each_chunk<F: FnMut(u8, i32, i32, usize), G: FnMut(u16, u8)>(
        &self,
        mut f: F,
        mut g: G,
    ) {
        let mut dim = 0u8;
        while dim < 3 {
            let start = self.dim_start(dim);
            let end = self.dim_end(dim);
            let mut i = start;
            while i < end {
                let r = self.get_rec(i);
                let hcx = r.x0 >> 4;
                let hcz = r.z0 >> 4;
                let gs = i;
                while i < end {
                    let r2 = self.get_rec(i);
                    if (r2.x0 >> 4) != hcx || (r2.z0 >> 4) != hcz {
                        break;
                    }
                    i += 1;
                }
                f(dim, hcx, hcz, i - gs);
                let mut j = gs;
                while j < i {
                    let rj = self.get_rec(j);
                    let lx = (rj.x0 - hcx * 16) as usize;
                    let lz = (rj.z0 - hcz * 16) as usize;
                    g(encode(lx, rj.y0 as usize, lz), rj.blk);
                    j += 1;
                }
            }
            dim += 1;
        }
    }

    /// Every edited cell as world coordinates: `f(dim, x, y, z, block)`.
    #[inline(never)]
    #[optimize(size)]
    pub fn for_each<F: FnMut(u8, i32, i32, i32, u8)>(&self, mut f: F) {
        let mut dim = 0u8;
        while dim < 3 {
            let mut i = self.dim_start(dim);
            let end = self.dim_end(dim);
            while i < end {
                let r = self.get_rec(i);
                if r.line {
                    let n = line_len(&r) as i32;
                    let mut t = 0;
                    while t < n {
                        let (x, y, z) = line_cell(&r, t);
                        f(dim, x, y, z, r.blk);
                        t += 1;
                    }
                } else {
                    let mut y = r.y0;
                    while y <= r.y1 {
                        let mut z = r.z0;
                        while z <= r.z1 {
                            let mut x = r.x0;
                            while x <= r.x1 {
                                f(dim, x, y, z, r.blk);
                                x += 1;
                            }
                            z += 1;
                        }
                        y += 1;
                    }
                }
                i += 1;
            }
            dim += 1;
        }
    }

    fn cell_count(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0;
        while i < self.n {
            n += volume(&self.get_rec(i));
            i += 1;
        }
        n
    }
    fn legacy_cell_count(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0;
        while i < self.n {
            let r = self.get_rec(i);
            if let Some(c) = clipped_to_chunk(&r, r.x0 >> 4, r.z0 >> 4) {
                n += volume(&c);
            }
            i += 1;
        }
        n
    }

    /// Bytes the legacy flat card layout needs for the represented cells.
    pub fn card_bytes(&self) -> usize {
        2 + self.nck * CHUNK_REC + self.legacy_cell_count() * EDIT_REC
    }

    /// Lay the edits out in the legacy flat cell layout, expanding boxes in
    /// their home chunk. New saves use `write_packed`; this remains for the
    /// v13-14 reader/tools (and cannot represent cross-chunk boxes exactly).
    #[inline(never)]
    #[optimize(size)]
    pub fn write_card(&self, out: &mut [u8]) -> usize {
        let put16 = |o: &mut [u8], at: usize, v: u16| {
            o[at] = v as u8;
            o[at + 1] = (v >> 8) as u8;
        };
        let mut dst = 2usize;
        let mut dim = 0u8;
        while dim < 3 {
            let start = self.dim_start(dim);
            let end = self.dim_end(dim);
            let mut i = start;
            while i < end {
                let r = self.get_rec(i);
                let hcx = r.x0 >> 4;
                let hcz = r.z0 >> 4;
                let gs = i;
                while i < end {
                    let r2 = self.get_rec(i);
                    if (r2.x0 >> 4) != hcx || (r2.z0 >> 4) != hcz {
                        break;
                    }
                    i += 1;
                }
                let mut cells = 0usize;
                let mut j = gs;
                while j < i {
                    let rj = self.get_rec(j);
                    if let Some(c) = clipped_to_chunk(&rj, hcx, hcz) {
                        cells += volume(&c);
                    }
                    j += 1;
                }
                let header = dst;
                out[dst] = dim;
                put16(out, dst + 1, hcx as u16);
                put16(out, dst + 3, hcz as u16);
                put16(out, dst + 5, cells as u16);
                dst += CHUNK_REC;
                j = gs;
                while j < i {
                    let rj = self.get_rec(j);
                    if let Some(c) = clipped_to_chunk(&rj, hcx, hcz) {
                        if c.line {
                            let n = line_len(&c) as i32;
                            let mut t = 0;
                            while t < n {
                                let (x, y, z) = line_cell(&c, t);
                                let lx = (x - hcx * 16) as usize;
                                let lz = (z - hcz * 16) as usize;
                                put16(out, dst, encode(lx, y as usize, lz));
                                out[dst + 2] = rj.blk;
                                dst += EDIT_REC;
                                t += 1;
                            }
                        } else {
                            let mut y = c.y0;
                            while y <= c.y1 {
                                let mut z = c.z0;
                                while z <= c.z1 {
                                    let mut x = c.x0;
                                    while x <= c.x1 {
                                        let lx = (x - hcx * 16) as usize;
                                        let lz = (z - hcz * 16) as usize;
                                        put16(out, dst, encode(lx, y as usize, lz));
                                        out[dst + 2] = rj.blk;
                                        dst += EDIT_REC;
                                        x += 1;
                                    }
                                    z += 1;
                                }
                                y += 1;
                            }
                        }
                    }
                    j += 1;
                }
                let _ = header;
            }
            dim += 1;
        }
        put16(out, 0, self.nck as u16);
        dst
    }

    /// Check the bytes of the legacy flat cell layout without keeping
    /// anything. Their length if they are whole and fit `CAP`, else None.
    pub fn validate_card(src: &[u8]) -> Option<usize> {
        let get16 = |at: usize| -> Option<usize> {
            Some(*src.get(at)? as usize | (*src.get(at + 1)? as usize) << 8)
        };
        let chunks = get16(0)?;
        if chunks > CHUNKS {
            return None;
        }
        let (mut at, mut total) = (2, 0);
        let mut c = 0;
        while c < chunks {
            let dim = *src.get(at)?;
            let n = get16(at + 5)?;
            at += CHUNK_REC;
            total += n;
            if dim > 2 || total > CAP || at + n * EDIT_REC > src.len() {
                return None;
            }
            let mut k = 0;
            while k < n {
                if get16(at + k * EDIT_REC)? >= 64 * 256 {
                    return None;
                }
                k += 1;
            }
            at += n * EDIT_REC;
            c += 1;
        }
        Some(at)
    }

    /// Read what `write_card` wrote (an old v13-14 save), adding to this
    /// store (blocks go through `fix`). None if it is short, out of range or
    /// does not fit.
    pub fn read_card<F: Fn(u8) -> u8>(&mut self, src: &[u8], fix: F) -> Option<usize> {
        let get16 = |at: usize| -> Option<u16> {
            Some(*src.get(at)? as u16 | (*src.get(at + 1)? as u16) << 8)
        };
        let chunks = get16(0)? as usize;
        if chunks > CHUNKS {
            return None;
        }
        let mut at = 2;
        let mut c = 0;
        while c < chunks {
            let dim = *src.get(at)?;
            let cx = get16(at + 1)? as i16 as i32;
            let cz = get16(at + 3)? as i16 as i32;
            let n = get16(at + 5)? as usize;
            at += CHUNK_REC;
            if dim > 2 || at + n * EDIT_REC > src.len() {
                return None;
            }
            let mut k = 0;
            while k < n {
                let idx = get16(at)?;
                let b = fix(src[at + 2]);
                at += EDIT_REC;
                if idx >= 64 * 256 {
                    return None;
                }
                let x = cx * 16 + (idx & 15) as i32;
                let z = cz * 16 + ((idx >> 4) & 15) as i32;
                if !self.record(dim, x, (idx >> 8) as i32, z, b) {
                    return None;
                }
                k += 1;
            }
            c += 1;
        }
        Some(at)
    }

    /// Does `r` overlap any stored shape in `dim`?
    fn overlaps_any(&self, dim: u8, r: &Rec) -> bool {
        let (minx, maxx, minz, maxz) = bbox(r);
        let end = self.dim_end(dim);
        let lo_hcx = (minx - MAX_EXT) >> 4;
        let hi_hcx = maxx >> 4;
        let lo_hcz = (minz - MAX_EXT) >> 4;
        let hi_hcz = (maxz + MAX_EXT) >> 4;
        let mut hcx = lo_hcx;
        while hcx <= hi_hcx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let o = self.get_rec(i);
                if (o.x0 >> 4) != hcx || (o.z0 >> 4) > hi_hcz {
                    break;
                }
                if shapes_intersect(&o, r) {
                    return true;
                }
                i += 1;
            }
            hcx += 1;
        }
        false
    }

    /// Fill the 16x16x16 bitset `scratch` from all AIR box/line records of
    /// this home chunk lying inside the chunk and the y window at `wy`.
    #[inline(never)]
    #[optimize(size)]
    fn fill_air_region(
        &mut self,
        dim: u8,
        hcx: i32,
        hcz: i32,
        wy: i32,
    ) -> usize {
        self.scratch = [0; 512];
        let rx = hcx * 16;
        let rz = hcz * 16;
        let mut count = 0usize;
        let end = self.dim_end(dim);
        let mut i = self.lower_bound_home(dim, hcx, hcz);
        while i < end {
            let r = self.get_rec(i);
            if (r.x0 >> 4) != hcx || (r.z0 >> 4) != hcz {
                break;
            }
            if air_in_region(&r, rx, wy, rz) {
                count += 1;
                if r.line {
                    let n = line_len(&r) as i32;
                    let mut t = 0;
                    while t < n {
                        let (x, y, z) = line_cell(&r, t);
                        air_bit_set(&mut self.scratch, x - rx, y - wy, z - rz);
                        t += 1;
                    }
                } else {
                    let mut y = r.y0;
                    while y <= r.y1 {
                        let mut z = r.z0;
                        while z <= r.z1 {
                            let mut x = r.x0;
                            while x <= r.x1 {
                                air_bit_set(&mut self.scratch, x - rx, y - wy, z - rz);
                                x += 1;
                            }
                            z += 1;
                        }
                        y += 1;
                    }
                }
            }
            i += 1;
        }
        count
    }

    /// Greedy maximal-box pass over the 16x16x16 bitset; clears the cells it
    /// consumes and returns how many boxes the filled volume needs.
    #[inline(never)]
    #[optimize(size)]
    fn air_grid_count(&mut self) -> usize {
        let mut count = 0usize;
        let mut y = 0i32;
        while y < 16 {
            let mut z = 0i32;
            while z < 16 {
                let mut x = 0i32;
                while x < 16 {
                    if air_bit(&self.scratch, x, y, z) {
                        let mut x1 = x;
                        while x1 + 1 < 16 && air_bit(&self.scratch, x1 + 1, y, z) {
                            x1 += 1;
                        }
                        let mut z1 = z;
                        'z: while z1 + 1 < 16 {
                            let mut xx = x;
                            while xx <= x1 {
                                if !air_bit(&self.scratch, xx, y, z1 + 1) {
                                    break 'z;
                                }
                                xx += 1;
                            }
                            z1 += 1;
                        }
                        let mut y1 = y;
                        'y: while y1 + 1 < 16 {
                            let mut zz = z;
                            while zz <= z1 {
                                let mut xx = x;
                                while xx <= x1 {
                                    if !air_bit(&self.scratch, xx, y1 + 1, zz) {
                                        break 'y;
                                    }
                                    xx += 1;
                                }
                                zz += 1;
                            }
                            y1 += 1;
                        }
                        let mut yy = y;
                        while yy <= y1 {
                            let mut zz = z;
                            while zz <= z1 {
                                let mut xx = x;
                                while xx <= x1 {
                                    air_bit_clear(&mut self.scratch, xx, yy, zz);
                                    xx += 1;
                                }
                                zz += 1;
                            }
                            yy += 1;
                        }
                        count += 1;
                    }
                    x += 1;
                }
                z += 1;
            }
            y += 1;
        }
        count
    }

    /// Emit the same greedy boxes from the bitset back into the sorted table.
    #[inline(never)]
    #[optimize(size)]
    fn air_grid_emit(&mut self, dim: u8, hcx: i32, hcz: i32, wy: i32) {
        let rx = hcx * 16;
        let rz = hcz * 16;
        let mut y = 0i32;
        while y < 16 {
            let mut z = 0i32;
            while z < 16 {
                let mut x = 0i32;
                while x < 16 {
                    if air_bit(&self.scratch, x, y, z) {
                        let mut x1 = x;
                        while x1 + 1 < 16 && air_bit(&self.scratch, x1 + 1, y, z) {
                            x1 += 1;
                        }
                        let mut z1 = z;
                        'z: while z1 + 1 < 16 {
                            let mut xx = x;
                            while xx <= x1 {
                                if !air_bit(&self.scratch, xx, y, z1 + 1) {
                                    break 'z;
                                }
                                xx += 1;
                            }
                            z1 += 1;
                        }
                        let mut y1 = y;
                        'y: while y1 + 1 < 16 {
                            let mut zz = z;
                            while zz <= z1 {
                                let mut xx = x;
                                while xx <= x1 {
                                    if !air_bit(&self.scratch, xx, y1 + 1, zz) {
                                        break 'y;
                                    }
                                    xx += 1;
                                }
                                zz += 1;
                            }
                            y1 += 1;
                        }
                        let mut yy = y;
                        while yy <= y1 {
                            let mut zz = z;
                            while zz <= z1 {
                                let mut xx = x;
                                while xx <= x1 {
                                    air_bit_clear(&mut self.scratch, xx, yy, zz);
                                    xx += 1;
                                }
                                zz += 1;
                            }
                            yy += 1;
                        }
                        let rec = Rec {
                            x0: rx + x,
                            z0: rz + z,
                            x1: rx + x1,
                            z1: rz + z1,
                            y0: wy + y,
                            y1: wy + y1,
                            blk: 0,
                            line: false,
                        };
                        let _ = self.insert_sorted(dim, &rec);
                    }
                    x += 1;
                }
                z += 1;
            }
            y += 1;
        }
    }

    /// Coalesce AIR overrides in one 16x16x16 chunk window when that strictly
    /// reduces the record count. Returns records saved.
    #[inline(never)]
    #[optimize(size)]
    fn compact_air_region(
        &mut self,
        dim: u8,
        hcx: i32,
        hcz: i32,
        wy: i32,
    ) -> usize {
        let rx = hcx * 16;
        let rz = hcz * 16;
        let old = self.fill_air_region(dim, hcx, hcz, wy);
        if old < 2 {
            return 0;
        }
        let new = self.air_grid_count();
        if new >= old {
            return 0;
        }
        let again = self.fill_air_region(dim, hcx, hcz, wy);
        if again != old {
            return 0;
        }
        let mut i = self.lower_bound_home(dim, hcx, hcz);
        while i < self.dim_end(dim) {
            let r = self.get_rec(i);
            if (r.x0 >> 4) != hcx || (r.z0 >> 4) != hcz {
                break;
            }
            if air_in_region(&r, rx, wy, rz) {
                self.remove_raw(dim, i);
            } else {
                i += 1;
            }
        }
        self.air_grid_emit(dim, hcx, hcz, wy);
        old - new
    }

    /// Coalesce fragmented AIR edits into maximal boxes in overlapping
    /// 16x16x16 home-chunk windows (x/z = chunk, y windows stepped by 8).
    /// Random leaf decay can leave dozens of AIR boxes where a few cover the
    /// same cells; this pass is meant for the quiet save/load paths, and never
    /// increases the record count.
    #[inline(never)]
    #[optimize(size)]
    pub fn compact_air(&mut self) -> usize {
        let mut saved = 0usize;
        let mut dim = 0u8;
        while dim < 3 {
            let mut i = self.dim_start(dim);
            while i < self.dim_end(dim) {
                let r = self.get_rec(i);
                let (hcx, hcz) = (r.x0 >> 4, r.z0 >> 4);
                let end = self.dim_end(dim);
                let mut j = i + 1;
                while j < end {
                    let r2 = self.get_rec(j);
                    if (r2.x0 >> 4) != hcx || (r2.z0 >> 4) != hcz {
                        break;
                    }
                    j += 1;
                }
                // Which overlapping y windows (0,8,..,48) fully contain an
                // AIR record of this chunk?
                let mut mask = 0u8;
                let mut k = i;
                while k < j {
                    let rr = self.get_rec(k);
                    if rr.blk == 0 {
                        let xa = rr.x0.min(rr.x1);
                        let xb = rr.x0.max(rr.x1);
                        let ya = rr.y0.min(rr.y1);
                        let yb = rr.y0.max(rr.y1);
                        let za = rr.z0.min(rr.z1);
                        let zb = rr.z0.max(rr.z1);
                        if xa >= hcx * 16 && xb < hcx * 16 + 16
                            && za >= hcz * 16 && zb < hcz * 16 + 16
                        {
                            let mut w = 0i32;
                            while w <= 6 {
                                let wy = w * 8;
                                if ya >= wy && yb < wy + 16 {
                                    mask |= 1u8 << w;
                                }
                                w += 1;
                            }
                        }
                    }
                    k += 1;
                }
                let mut w = 0u8;
                while w <= 6 {
                    if mask & (1u8 << w) != 0 {
                        saved += self.compact_air_region(dim, hcx, hcz, w as i32 * 8);
                    }
                    w += 1;
                }
                let end2 = self.dim_end(dim);
                let mut next = i + 1;
                while next < end2 {
                    let r2 = self.get_rec(next);
                    if (r2.x0 >> 4) != hcx || (r2.z0 >> 4) != hcz {
                        break;
                    }
                    next += 1;
                }
                i = next;
            }
            dim += 1;
        }
        saved
    }

    /// Append a record from a canonical v22+ packed save. The writer emits
    /// the already-disjoint, already-merged store in key order, so loading
    /// each record straight into its sorted slot avoids the O(records^2)
    /// overlap and neighbour-merge scans that old/crafted shapes need.
    #[inline(never)]
    #[optimize(size)]
    fn load_direct(&mut self, dim: u8, r: &Rec) -> bool {
        if dim > 2 || !encodable(r) || !self.placement_fits(dim, None, &[*r]) {
            return false;
        }
        let pos = self.lower_bound_rec(dim, r);
        self.insert_raw(dim, pos, r);
        true
    }

    /// Insert a box or line read from a card. Disjoint shapes go in as one
    /// record and merge with neighbours; overlapping shapes fall back to
    /// cell-by-cell last-write-wins, matching the old reader.
    fn load_shape(&mut self, dim: u8, r: Rec) -> bool {
        if !encodable(&r) {
            return false;
        }
        if !self.overlaps_any(dim, &r) && self.placement_fits(dim, None, &[r]) {
            let at = self.insert_sorted(dim, &r);
            let _ = self.merge_at(dim, at);
            return true;
        }
        if r.line {
            let n = line_len(&r) as i32;
            let mut t = 0;
            while t < n {
                let (x, y, z) = line_cell(&r, t);
                if !self.record(dim, x, y, z, r.blk) {
                    return false;
                }
                t += 1;
            }
            return true;
        }
        let mut y = r.y0;
        while y <= r.y1 {
            let mut z = r.z0;
            while z <= r.z1 {
                let mut x = r.x0;
                while x <= r.x1 {
                    if !self.record(dim, x, y, z, r.blk) {
                        return false;
                    }
                    x += 1;
                }
                z += 1;
            }
            y += 1;
        }
        true
    }

    fn load_box(&mut self, dim: u8, r: Rec) -> bool {
        self.load_shape(dim, r)
    }

    fn load_line(&mut self, dim: u8, r: Rec) -> bool {
        self.load_shape(dim, r)
    }

    /// Fast path for tools and generators: insert one disjoint box. Overlapping
    /// or adjacent inputs fall back to the normal last-write / merge rules.
    pub fn record_box(
        &mut self,
        dim: u8,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        blk: u8,
    ) -> bool {
        if dim > 2 {
            return false;
        }
        self.load_box(
            dim,
            Rec {
                x0,
                z0,
                x1,
                z1,
                y0,
                y1,
                blk,
                line: false,
            },
        )
    }

    /// `write_card` with boxes kept compact and rows still run-length packed.
    /// Packs straight from the box table; `out` needs `CARD_MAX` bytes.
    #[inline(never)]
    #[optimize(size)]
    pub fn write_packed(&self, out: &mut [u8]) -> usize {
        let put16 = |o: &mut [u8], at: usize, v: u16| {
            o[at] = v as u8;
            o[at + 1] = (v >> 8) as u8;
        };
        let mut dst = 2usize;
        let mut headers = 0u16;
        let mut dim = 0u8;
        while dim < 3 {
            let start = self.dim_start(dim);
            let end = self.dim_end(dim);
            let mut i = start;
            while i < end {
                let gs = i;
                let first = self.get_rec(i);
                let hcx = first.x0 >> 4;
                let hcz = first.z0 >> 4;
                while i < end {
                    let r2 = self.get_rec(i);
                    if (r2.x0 >> 4) != hcx || (r2.z0 >> 4) != hcz {
                        break;
                    }
                    i += 1;
                }
                out[dst] = dim;
                put16(out, dst + 1, hcx as u16);
                put16(out, dst + 3, hcz as u16);
                let count_at = dst + 5;
                dst += CHUNK_REC;
                headers += 1;
                let mut records = 0u16;
                let mut j = gs;
                while j < i {
                    let r = self.get_rec(j);
                    let lx = (r.x0 - hcx * 16) as usize;
                    let lz = (r.z0 - hcz * 16) as usize;
                    let idx = encode(lx, r.y0 as usize, lz);
                    let same_cx = (r.x0.max(r.x1) >> 4) == hcx;
                    let same_cz = (r.z0.max(r.z1) >> 4) == hcz;
                    if r.line {
                        let (dir, len) = line_dir_len(&r);
                        let v = (LINE_MARK << 20)
                            | ((dir as u32 & 0xF) << 16)
                            | ((len - 2) as u32 & 0x7F);
                        put16(out, dst, idx | WBOX);
                        out[dst + 2] = r.blk;
                        out[dst + 3] = v as u8;
                        out[dst + 4] = (v >> 8) as u8;
                        out[dst + 5] = (v >> 16) as u8;
                        dst += WORLD_BOX_REC;
                    } else if r.x0 == r.x1 && r.z0 == r.z1 && r.y0 == r.y1 {
                        put16(out, dst, idx);
                        out[dst + 2] = r.blk;
                        dst += EDIT_REC;
                    } else if r.y0 == r.y1 && r.z0 == r.z1 && same_cx {
                        put16(out, dst, idx | RUN);
                        out[dst + 2] = r.blk;
                        out[dst + 3] = (r.x1 - r.x0) as u8;
                        dst += 4;
                    } else if same_cx && same_cz {
                        let hlx = (r.x1 - hcx * 16) as usize;
                        let hlz = (r.z1 - hcz * 16) as usize;
                        let hi = encode(hlx, r.y1 as usize, hlz);
                        put16(out, dst, idx | BOX);
                        out[dst + 2] = r.blk;
                        put16(out, dst + 3, hi);
                        dst += BOX_REC;
                    } else {
                        let ex = (r.x1 - r.x0) as u32;
                        let ez = (r.z1 - r.z0) as u32;
                        let y1 = r.y1 as u32;
                        let v = ex | (ez << 7) | (y1 << 14);
                        put16(out, dst, idx | WBOX);
                        out[dst + 2] = r.blk;
                        out[dst + 3] = v as u8;
                        out[dst + 4] = (v >> 8) as u8;
                        out[dst + 5] = (v >> 16) as u8;
                        dst += WORLD_BOX_REC;
                    }
                    records += 1;
                    j += 1;
                }
                if self.is_protected(dim, hcx, hcz) {
                    records |= PROTECTED;
                }
                put16(out, count_at, records);
            }
            dim += 1;
        }
        let mut p = 0usize;
        while p < self.pn {
            let pd = self.pdim[p];
            let px = self.pcx[p] as i32;
            let pz = self.pcz[p] as i32;
            if !self.home_exists(pd, px, pz) {
                out[dst] = pd;
                put16(out, dst + 1, px as u16);
                put16(out, dst + 3, pz as u16);
                put16(out, dst + 5, PROTECTED);
                dst += CHUNK_REC;
                headers += 1;
            }
            p += 1;
        }
        put16(out, 0, headers);
        dst
    }

    /// Check the packed layout. Old v15-v20 single-cell/run records, v21
    /// local boxes and v22 world boxes are all accepted.
    #[inline(never)]
    #[optimize(size)]
    fn walk_packed(
        src: &[u8],
        mut edits: Option<&mut Edits>,
        fix: fn(u8) -> u8,
        direct: bool,
    ) -> Option<usize> {
        let get16 = |at: usize| -> Option<u16> {
            Some(*src.get(at)? as u16 | (*src.get(at + 1)? as u16) << 8)
        };
        let chunks = get16(0)? as usize;
        if chunks > CHUNKS {
            return None;
        }
        let mut at = 2;
        let mut c = 0;
        while c < chunks {
            let dim = *src.get(at)?;
            let cx = get16(at + 1)? as i16 as i32;
            let cz = get16(at + 3)? as i16 as i32;
            let raw_records = get16(at + 5)?;
            let records = raw_records & !PROTECTED;
            let protected = raw_records & PROTECTED != 0;
            at += CHUNK_REC;
            if dim > 2 {
                return None;
            }
            if protected {
                if let Some(e) = edits.as_deref_mut() {
                    if !e.add_protected_loaded(dim, cx, cz) {
                        return None;
                    }
                }
            }
            let mut r = 0;
            while r < records {
                let tag = get16(at)?;
                let b = *src.get(at + 2)?;
                if tag & WBOX == WBOX {
                    let lo = tag & !WBOX;
                    let v = *src.get(at + 3)? as u32
                        | ((*src.get(at + 4)? as u32) << 8)
                        | ((*src.get(at + 5)? as u32) << 16);
                    at += WORLD_BOX_REC;
                    let lx = (lo & 15) as i32;
                    let lz = ((lo >> 4) & 15) as i32;
                    let y0 = ((lo >> 8) & 0x3F) as i32;
                    let x0 = cx * 16 + lx;
                    let z0 = cz * 16 + lz;
                    let marker = v >> 20;
                    if marker == LINE_MARK {
                        if (v & 0x0F80) != 0 {
                            return None;
                        }
                        let dir = ((v >> 16) & 0xF) as usize;
                        let len = ((v & 0x7F) as i32) + 2;
                        if dir >= LINE_DIRS.len() {
                            return None;
                        }
                        let (sx, sy, sz) = LINE_DIRS[dir];
                        let rec = Rec {
                            x0,
                            z0,
                            x1: x0 + sx * (len - 1),
                            z1: z0 + sz * (len - 1),
                            y0,
                            y1: y0 + sy * (len - 1),
                            blk: b,
                            line: true,
                        };
                        if !encodable(&rec) {
                            return None;
                        }
                        if let Some(e) = edits.as_deref_mut() {
                            let rec = Rec {
                                blk: fix(rec.blk),
                                ..rec
                            };
                            let ok = if direct {
                                e.load_direct(dim, &rec)
                            } else {
                                e.load_line(dim, rec)
                            };
                            if !ok {
                                return None;
                            }
                        }
                    } else {
                        if marker != 0 {
                            return None;
                        }
                        let ex = (v & 0x7F) as i32;
                        let ez = ((v >> 7) & 0x7F) as i32;
                        let y1 = ((v >> 14) & 0x3F) as i32;
                        if y1 < y0 {
                            return None;
                        }
                        let rec = Rec {
                            x0,
                            z0,
                            x1: x0 + ex,
                            z1: z0 + ez,
                            y0,
                            y1,
                            blk: b,
                            line: false,
                        };
                        if !encodable(&rec) {
                            return None;
                        }
                        if let Some(e) = edits.as_deref_mut() {
                            let rec = Rec {
                                blk: fix(rec.blk),
                                ..rec
                            };
                            let ok = if direct {
                                e.load_direct(dim, &rec)
                            } else {
                                e.load_box(dim, rec)
                            };
                            if !ok {
                                return None;
                            }
                        }
                    }
                } else if tag & RUN != 0 {
                    let len = 1 + *src.get(at + 3)? as usize;
                    at += 4;
                    let first = (tag & !RUN) as usize;
                    if first + len > 64 * 256 {
                        return None;
                    }
                    if direct {
                        let x0 = cx * 16 + (first & 15) as i32;
                        let z0 = cz * 16 + ((first >> 4) & 15) as i32;
                        let y0 = (first >> 8) as i32;
                        let rec = Rec {
                            x0,
                            z0,
                            x1: x0 + len as i32 - 1,
                            z1: z0,
                            y0,
                            y1: y0,
                            blk: fix(b),
                            line: false,
                        };
                        if x0 > WORLD_MAX || x0 + len as i32 - 1 < WORLD_MIN {
                            return None;
                        }
                        if let Some(e) = edits.as_deref_mut() {
                            if !e.load_direct(dim, &rec) {
                                return None;
                            }
                        }
                    } else {
                        let mut idx = first;
                        while idx < first + len {
                            let x = cx * 16 + (idx & 15) as i32;
                            let z = cz * 16 + ((idx >> 4) & 15) as i32;
                            if x < WORLD_MIN || x > WORLD_MAX || z < WORLD_MIN || z > WORLD_MAX {
                                return None;
                            }
                            if let Some(e) = edits.as_deref_mut() {
                                let b = fix(b);
                                if !e.record(dim, x, (idx >> 8) as i32, z, b) {
                                    return None;
                                }
                            }
                            idx += 1;
                        }
                    }
                } else if tag & BOX != 0 {
                    let lo = tag & !BOX;
                    let hi = get16(at + 3)?;
                    at += BOX_REC;
                    if hi >= 64 * 256 {
                        return None;
                    }
                    let (x0, y0, z0) = decode(lo);
                    let (x1, y1, z1) = decode(hi);
                    if x0 > x1 || y0 > y1 || z0 > z1 {
                        return None;
                    }
                    let rec = Rec {
                        x0: cx * 16 + x0 as i32,
                        z0: cz * 16 + z0 as i32,
                        x1: cx * 16 + x1 as i32,
                        z1: cz * 16 + z1 as i32,
                        y0: y0 as i32,
                        y1: y1 as i32,
                        blk: b,
                        line: false,
                    };
                    if !encodable(&rec) {
                        return None;
                    }
                    if let Some(e) = edits.as_deref_mut() {
                        let rec = Rec {
                            blk: fix(rec.blk),
                            ..rec
                        };
                        let ok = if direct {
                            e.load_direct(dim, &rec)
                        } else {
                            e.load_box(dim, rec)
                        };
                        if !ok {
                            return None;
                        }
                    }
                } else {
                    let idx = tag as usize;
                    at += EDIT_REC;
                    if idx >= 64 * 256 {
                        return None;
                    }
                    let x = cx * 16 + (idx & 15) as i32;
                    let z = cz * 16 + ((idx >> 4) & 15) as i32;
                    if x < WORLD_MIN || x > WORLD_MAX || z < WORLD_MIN || z > WORLD_MAX {
                        return None;
                    }
                    if let Some(e) = edits.as_deref_mut() {
                        let b = fix(b);
                        let ok = if direct {
                            let y = (idx >> 8) as i32;
                            let rec = Rec {
                                x0: x, z0: z, x1: x, z1: z,
                                y0: y, y1: y, blk: b, line: false,
                            };
                            e.load_direct(dim, &rec)
                        } else {
                            e.record(dim, x, (idx >> 8) as i32, z, b)
                        };
                        if !ok {
                            return None;
                        }
                    }
                }
                r += 1;
            }
            c += 1;
        }
        Some(at)
    }

    /// `validate_card` for the packed layout.
    #[inline(never)]
    #[optimize(size)]
    pub fn validate_packed(src: &[u8]) -> Option<usize> {
        Self::walk_packed(src, None, |b| b, false)
    }

    /// `read_card` for the packed layout (merges old/legacy records).
    #[inline(never)]
    #[optimize(size)]
    pub fn read_packed(&mut self, src: &[u8], fix: fn(u8) -> u8) -> Option<usize> {
        Self::walk_packed(src, Some(self), fix, false)
    }

    /// Fast reader for canonical v22+ packed saves. The card writer stores
    /// disjoint, merged shapes in sorted key order, so each one appends
    /// straight into the table without the merge/overlap scans.
    #[inline(never)]
    #[optimize(size)]
    pub fn read_packed_direct(&mut self, src: &[u8], fix: fn(u8) -> u8) -> Option<usize> {
        Self::walk_packed(src, Some(self), fix, true)
    }
}

/// The most bytes the edits can take on the packed card: every record a world box.
pub const CARD_MAX: usize = 2 + CHUNKS * CHUNK_REC + CAP * WORLD_BOX_REC;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_write_wins_and_counts_once() {
        let mut e = Box::new(Edits::new());
        assert!(e.record(0, 5, 10, 7, 3));
        assert!(e.record(0, 5, 10, 7, 9));
        assert_eq!(e.len(), 1);
        assert_eq!(e.get(0, 5, 10, 7), Some(9));
        assert_eq!(e.get(1, 5, 10, 7), None);
        assert_eq!(e.get(0, 5, 11, 7), None);
    }

    #[test]
    fn negative_coordinates_split_into_the_right_chunk() {
        let mut e = Box::new(Edits::new());
        e.record(0, -1, 0, -1, 4);
        e.record(0, -17, 3, 16, 5);
        let mut seen = Vec::new();
        e.for_chunk(0, -1, -1, |x, y, z, b| seen.push((x, y, z, b)));
        assert_eq!(seen, vec![(15, 0, 15, 4)]);
        let mut seen = Vec::new();
        e.for_chunk(0, -2, 1, |x, y, z, b| seen.push((x, y, z, b)));
        assert_eq!(seen, vec![(15, 3, 0, 5)]);
    }

    #[test]
    fn replay_reads_only_its_chunk() {
        let mut e = Box::new(Edits::new());
        for i in 0..100 {
            e.record(0, i, 5, 0, 7);
        }
        let mut n = 0;
        e.for_chunk(0, 0, 0, |_, _, _, _| n += 1);
        assert_eq!(n, 16);
        let mut n = 0;
        e.for_chunk(0, 6, 0, |_, _, _, _| n += 1);
        assert_eq!(n, 4);
    }

    #[test]
    fn a_wall_is_one_record_and_expands_back_to_its_cells() {
        let mut e = Box::new(Edits::new());
        for z in 0..16 {
            for x in 0..16 {
                assert!(e.record(0, x, 10, z, 5));
            }
        }
        assert_eq!(e.len(), 1);
        assert_eq!(e.get(0, 7, 10, 11), Some(5));
        let mut seen = 0;
        e.for_chunk(0, 0, 0, |_, _, _, _| seen += 1);
        assert_eq!(seen, 256);
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        assert_eq!(back.len(), 1);
        assert_eq!(back.get(0, 15, 10, 15), Some(5));
    }

    #[test]
    fn growing_an_l_shape_does_not_fill_the_missing_corner() {
        let mut e = Box::new(Edits::new());
        assert!(e.record(0, 0, 10, 0, 5));
        assert!(e.record(0, 1, 10, 0, 5));
        assert!(e.record(0, 0, 10, 1, 5));
        assert_eq!(e.get(0, 0, 10, 0), Some(5));
        assert_eq!(e.get(0, 1, 10, 0), Some(5));
        assert_eq!(e.get(0, 0, 10, 1), Some(5));
        assert_eq!(e.get(0, 1, 10, 1), None);
        let mut cells = 0;
        e.for_chunk(0, 0, 0, |_, _, _, _| cells += 1);
        assert_eq!(cells, 3);
    }

    #[test]
    fn overwriting_a_cell_inside_a_box_splits_and_keeps_the_rest() {
        let mut e = Box::new(Edits::new());
        for z in 0..4 {
            for x in 0..4 {
                assert!(e.record(0, x, 10, z, 5));
            }
        }
        assert_eq!(e.len(), 1);
        assert!(e.record(0, 2, 10, 1, 9));
        assert_eq!(e.get(0, 2, 10, 1), Some(9));
        assert_eq!(e.get(0, 0, 10, 0), Some(5));
        assert_eq!(e.get(0, 3, 10, 3), Some(5));
        let mut count = 0;
        e.for_chunk(0, 0, 0, |_, _, _, _| count += 1);
        assert_eq!(count, 16);
    }

    #[test]
    fn it_holds_far_more_than_the_old_log_and_says_when_full() {
        let mut e = Box::new(Edits::new());
        for i in 0..CAP as i32 {
            let (x, z) = ((i % 160) * 3 - 200, (i / 160) * 2 - 90);
            assert!(
                e.record(0, x, 20 + i % 30, z, 1 + (i % 100) as u8),
                "edit {i}"
            );
        }
        assert_eq!(e.len(), CAP);
        assert!(!e.record(0, 1000, 5, 1000, 1), "a new position needs room");
        assert!(e.record(0, -200, 20, -90, 77));
        assert_eq!(e.get(0, -200, 20, -90), Some(77));
    }

    #[test]
    fn totals_match_between_the_chains_and_the_walk() {
        let mut e = Box::new(Edits::new());
        for i in 0..3000i32 {
            e.record(
                (i % 3) as u8,
                i * 7 % 120 - 60,
                i % 64,
                i * 13 % 120 - 60,
                (i % 120) as u8,
            );
        }
        let mut by_chunk = 0usize;
        e.for_each_chunk(|_, _, _, n| by_chunk += n, |_, _| {});
        let mut by_edit = 0usize;
        e.for_each(|_, _, _, _, _| by_edit += 1);
        assert_eq!(by_chunk, e.len());
        assert!(by_edit >= e.len());
        assert!(
            e.card_bytes() < by_edit * 8,
            "{} bytes for {} cells",
            e.card_bytes(),
            by_edit
        );
    }

    #[test]
    fn the_card_layout_round_trips_and_rejects_damage() {
        let mut e = Box::new(Edits::new());
        for i in 0..2500i32 {
            e.record(
                (i % 3) as u8,
                i * 5 % 400 - 200,
                i % 64,
                i * 11 % 400 - 200,
                (i % 200) as u8 + 1,
            );
        }
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_card(&mut buf);
        assert_eq!(n, e.card_bytes());
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_card(&buf[..n], |b| b), Some(n));
        assert_eq!(back.len(), e.len());
        e.for_each(|d, x, y, z, b| assert_eq!(back.get(d, x, y, z), Some(b)));
        assert_eq!(Edits::validate_card(&buf[..n]), Some(n));
        assert_eq!(Edits::validate_card(&buf[..n - 1]), None);
        let mut again = Box::new(Edits::new());
        assert_eq!(again.read_card(&buf[..n - 1], |b| b), None);
        let mut bad = buf[..n].to_vec();
        bad[2 + 5] = 255;
        bad[2 + 6] = 255;
        assert_eq!(Box::new(Edits::new()).read_card(&bad, |b| b), None);
        assert_eq!(Edits::validate_card(&bad), None);
    }

    #[test]
    fn packed_edits_round_trip_and_shrink_runs() {
        let mut e = Box::new(Edits::new());
        for i in (0..1024i32).rev() {
            e.record(0, i % 32 - 16, 10, i / 32, 3);
        }
        for i in 0..500i32 {
            e.record(1, i * 7 % 300 - 150, i % 64, i * 13 % 300 - 150, (i % 250) as u8);
        }
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert!(
            n <= 2 + e.chunks() * CHUNK_REC + e.len() * WORLD_BOX_REC,
            "{n} bytes"
        );
        assert!(n < e.card_bytes(), "{n} vs {}", e.card_bytes());
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        assert_eq!(Edits::validate_packed(&buf[..n - 1]), None);
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        assert_eq!(back.len(), e.len());
        e.for_each(|d, x, y, z, b| assert_eq!(back.get(d, x, y, z), Some(b)));
    }

    #[test]
    fn a_full_store_of_unlike_neighbours_packs_no_larger() {
        let mut e = Box::new(Edits::new());
        // 3D pattern with a distinct colour along every face/diagonal step,
        // so neither boxes nor diagonal lines merge and every record is used.
        for i in 0..CAP {
            let x = (i & 15) as i32;
            let z = ((i >> 4) & 15) as i32;
            let y = ((i >> 8) & 15) as i32;
            let b = ((x + 16 * y + 32 * z) & 0xff) as u8;
            assert!(e.record(0, x, y, z, b));
        }
        assert_eq!(e.len(), CAP);
        let mut buf = vec![0u8; CARD_MAX];
        assert_eq!(e.write_packed(&mut buf), e.card_bytes());
    }

    #[test]
    fn a_held_back_store_fills_early_and_fits_a_block() {
        let mut e = Box::new(Edits::new());
        e.held_back = CAP - 2000;
        for i in 0..2000i32 {
            assert!(e.record(1, (i % 256) * 16, i / 256, 0, (i / 256 + 1) as u8));
        }
        assert_eq!(e.len(), 2000);
        assert!(!e.record(1, 1, 60, 1, 1));
        assert!(e.record(1, 0, 0, 0, 2), "a cell already held still changes");
        assert!(12 + e.card_bytes() + 256 <= 8192, "{}", e.card_bytes());
    }

    #[test]
    fn world_coordinates_round_trip_through_for_each() {
        let mut e = Box::new(Edits::new());
        e.record(2, -33, 63, 47, 200);
        let mut got = Vec::new();
        e.for_each(|d, x, y, z, b| got.push((d, x, y, z, b)));
        assert_eq!(got, vec![(2, -33, 63, 47, 200)]);
    }

    #[test]
    fn clearing_a_chunk_frees_only_its_edits() {
        let mut e = Box::new(Edits::new());
        e.record(0, 2, 10, 2, 1);
        e.record(0, 5, 10, 5, 2);
        e.record(0, 20, 10, 20, 3);
        e.record(0, 21, 10, 21, 4);
        assert_eq!(e.count_chunk(0, 0, 0), 2);
        assert_eq!(e.clear_chunk(0, 0, 0), 2);
        assert_eq!(e.count_chunk(0, 0, 0), 0);
        assert_eq!(e.get(0, 2, 10, 2), None);
        assert_eq!(e.get(0, 20, 10, 20), Some(3));
        assert_eq!(e.get(0, 21, 10, 21), Some(4));
        assert_eq!(e.len(), 2);
        assert!(e.record(0, 1, 1, 1, 9));
        assert_eq!(e.get(0, 1, 1, 1), Some(9));
    }

    #[test]
    fn inserting_an_earlier_cell_shifts_later_chunks() {
        let mut e = Box::new(Edits::new());
        e.record(0, 4, 10, 4, 1);
        e.record(0, 20, 10, 4, 2);
        e.record(0, 1, 10, 1, 3);
        assert_eq!(e.get(0, 4, 10, 4), Some(1));
        assert_eq!(e.get(0, 20, 10, 4), Some(2));
        assert_eq!(e.get(0, 1, 10, 1), Some(3));
        let mut a = Vec::new();
        e.for_chunk(0, 0, 0, |x, y, z, b| a.push((x, y, z, b)));
        assert_eq!(a, vec![(1, 10, 1, 3), (4, 10, 4, 1)]);
        let mut b = Vec::new();
        e.for_chunk(0, 1, 0, |x, y, z, blk| b.push((x, y, z, blk)));
        assert_eq!(b, vec![(4, 10, 4, 2)]);
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        e.for_each(|d, x, y, z, blk| assert_eq!(back.get(d, x, y, z), Some(blk)));
    }

    #[test]
    fn protected_chunks_round_trip() {
        let mut e = Box::new(Edits::new());
        e.record(0, 4, 10, 4, 3);
        e.record(0, 5, 10, 5, 7);
        e.record(0, 20, 10, 20, 6);
        assert!(e.set_protected(0, 0, 0, true));
        assert!(e.is_protected(0, 0, 0));
        assert!(!e.is_protected(0, 1, 1));
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        assert!(back.is_protected(0, 0, 0));
        assert!(!back.is_protected(0, 1, 1));
        assert_eq!(back.get(0, 20, 10, 20), Some(6));
        assert_eq!(back.clear_chunk(0, 1, 1), 1);
        assert_eq!(back.chunks(), 1);
        assert!(back.set_protected(0, 0, 0, false));
        assert!(!back.is_protected(0, 0, 0));
        assert!(back.record(0, 4, 10, 4, 9));
        assert_eq!(back.get(0, 4, 10, 4), Some(9));
    }

    #[test]
    fn syncing_a_chunk_drops_base_matches_and_keeps_chunk_links() {
        let mut e = Box::new(Edits::new());
        e.record(0, 4, 10, 4, 3);
        e.record(0, 5, 10, 4, 7);
        e.record(0, 20, 10, 4, 6);
        let idx: u16 = (10 << 8) | (4 << 4) | 4;
        let dropped = e.sync_chunk(0, 0, 0, |cell, b| {
            let base = if cell == idx { 3 } else { 2 };
            b != base
        });
        assert_eq!(dropped, 1);
        assert_eq!(e.get(0, 4, 10, 4), None);
        assert_eq!(e.get(0, 5, 10, 4), Some(7));
        assert_eq!(e.get(0, 20, 10, 4), Some(6));
        let dropped = e.sync_chunk(0, 1, 0, |_, _| false);
        assert_eq!(dropped, 1);
        assert_eq!(e.chunks(), 1);
        assert_eq!(e.len(), 1);
        assert_eq!(e.get(0, 5, 10, 4), Some(7));
        assert!(e.record(0, 1, 1, 1, 9));
        assert_eq!(e.get(0, 1, 1, 1), Some(9));
        assert_eq!(e.get(0, 5, 10, 4), Some(7));
    }

    #[test]
    fn syncing_splits_out_matching_cells_and_frees_a_whole_matching_box() {
        let mut e = Box::new(Edits::new());
        for y in 0..4 {
            for z in 0..4 {
                for x in 0..4 {
                    assert!(e.record(0, x, y + 10, z, 5));
                }
            }
        }
        assert_eq!(e.len(), 1);
        // One cell matches the terrain: split it out, leaving the rest boxed.
        let cell = encode(1, 11, 2);
        assert_eq!(e.sync_chunk(0, 0, 0, |c, _| c != cell), 1);
        assert_eq!(e.get(0, 1, 11, 2), None);
        let mut cells = 0;
        e.for_chunk(0, 0, 0, |_, _, _, b| {
            assert_eq!(b, 5);
            cells += 1;
        });
        assert_eq!(cells, 63);
        // Every remaining cell matches: the whole chunk is freed.
        assert_eq!(e.sync_chunk(0, 0, 0, |_, _| false), 63);
        assert_eq!(e.len(), 0);
        assert_eq!(e.chunks(), 0);
    }

    #[test]
    fn a_line_across_five_chunks_is_one_record() {
        let mut e = Box::new(Edits::new());
        for x in 0..80 {
            assert!(e.record(0, x, 10, 0, 5));
        }
        assert_eq!(e.len(), 1);
        assert_eq!(e.get(0, 0, 10, 0), Some(5));
        assert_eq!(e.get(0, 79, 10, 0), Some(5));
        let mut per_chunk = [0usize; 5];
        for c in 0..5 {
            e.for_chunk(0, c, 0, |_, _, _, b| {
                assert_eq!(b, 5);
                per_chunk[c as usize] += 1;
            });
            assert_eq!(e.count_chunk(0, c, 0), 1);
        }
        assert_eq!(per_chunk, [16, 16, 16, 16, 16]);
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert_eq!(n, 2 + CHUNK_REC + WORLD_BOX_REC);
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        assert_eq!(back.len(), 1);
        assert_eq!(back.get(0, 79, 10, 0), Some(5));
    }

    #[test]
    fn a_box_spans_at_most_128_blocks_per_axis() {
        let mut e = Box::new(Edits::new());
        for x in 0..129 {
            assert!(e.record(0, x, 4, 0, 7));
        }
        assert_eq!(e.len(), 2);
        assert_eq!(e.get(0, 127, 4, 0), Some(7));
        assert_eq!(e.get(0, 128, 4, 0), Some(7));
    }

    #[test]
    fn world_boxes_clear_and_sync_clip_only_their_chunk() {
        let mut e = Box::new(Edits::new());
        for x in 0..64 {
            assert!(e.record(0, x, 20, 0, 9));
        }
        assert_eq!(e.len(), 1);
        // Clear chunk 1 (x 16..31): the line becomes left and right pieces.
        assert_eq!(e.clear_chunk(0, 1, 0), 16);
        assert_eq!(e.len(), 2);
        assert_eq!(e.get(0, 15, 20, 0), Some(9));
        assert_eq!(e.get(0, 16, 20, 0), None);
        assert_eq!(e.get(0, 31, 20, 0), None);
        assert_eq!(e.get(0, 32, 20, 0), Some(9));
        // Sync chunk 2 (x 32..47): drop only the cells matching terrain.
        let idx = encode(0, 20, 0);
        let dropped = e.sync_chunk(0, 2, 0, |cell, _| cell != idx);
        assert_eq!(dropped, 1);
        assert_eq!(e.get(0, 32, 20, 0), None);
        assert_eq!(e.get(0, 33, 20, 0), Some(9));
        // Sync all of chunk 3 (x 48..63): the whole right piece goes.
        assert_eq!(e.sync_chunk(0, 3, 0, |_, _| false), 16);
        assert_eq!(e.count_chunk(0, 3, 0), 0);
        assert_eq!(e.get(0, 47, 20, 0), Some(9));
    }

    #[test]
    fn a_cross_chunk_box_round_trips_and_splits_in_the_middle() {
        let mut e = Box::new(Edits::new());
        for z in 0..40 {
            for x in 0..40 {
                assert!(e.record(0, x, 12, z, 3));
            }
        }
        assert_eq!(e.len(), 1);
        assert!(e.record(0, 20, 12, 20, 8));
        assert_eq!(e.get(0, 20, 12, 20), Some(8));
        assert_eq!(e.get(0, 0, 12, 0), Some(3));
        assert_eq!(e.get(0, 39, 12, 39), Some(3));
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        e.for_each(|d, x, y, z, b| assert_eq!(back.get(d, x, y, z), Some(b)));
        // The whole floor minus one cell is still not more than 6 pieces.
        assert!(back.len() <= 7);
    }

    #[test]
    fn old_packed_local_boxes_still_load() {
        // v21 bytes: one chunk (dim 0, cx 0, cz 0), one local box 0..2 x 5..5 x 0..2.
        let mut bytes = vec![0u8; 2 + CHUNK_REC + BOX_REC];
        bytes[0] = 1;
        bytes[2] = 0; // dim
        bytes[7] = 1; // records
        let lo = encode(0, 5, 0);
        let hi = encode(2, 5, 2);
        let at = 2 + CHUNK_REC;
        bytes[at..at + 2].copy_from_slice(&(lo | BOX).to_le_bytes());
        bytes[at + 2] = 4;
        bytes[at + 3..at + 5].copy_from_slice(&hi.to_le_bytes());
        assert_eq!(Edits::validate_packed(&bytes), Some(bytes.len()));
        let mut e = Box::new(Edits::new());
        assert_eq!(e.read_packed(&bytes, |b| b), Some(bytes.len()));
        assert_eq!(e.len(), 1);
        assert_eq!(e.get(0, 2, 5, 2), Some(4));
    }

    #[test]
    fn a_v21_chunk_local_floor_merges_into_one_world_box_on_load() {
        // Four 16x16 local boxes covering a 32x32 floor in a 2x2 chunk square.
        let mut bytes = vec![0u8; 2 + 4 * CHUNK_REC + 4 * BOX_REC];
        bytes[0] = 4;
        let lo = encode(0, 10, 0);
        let hi = encode(15, 10, 15);
        let mut at = 2;
        for c in 0..4i32 {
            let cx = c & 1;
            let cz = c >> 1;
            bytes[at] = 0;
            bytes[at + 1..at + 3].copy_from_slice(&(cx as i16).to_le_bytes());
            bytes[at + 3..at + 5].copy_from_slice(&(cz as i16).to_le_bytes());
            bytes[at + 5..at + 7].copy_from_slice(&1u16.to_le_bytes());
            at += CHUNK_REC;
            bytes[at..at + 2].copy_from_slice(&(lo | BOX).to_le_bytes());
            bytes[at + 2] = 5;
            bytes[at + 3..at + 5].copy_from_slice(&hi.to_le_bytes());
            at += BOX_REC;
        }
        assert_eq!(Edits::validate_packed(&bytes), Some(bytes.len()));
        let mut e = Box::new(Edits::new());
        assert_eq!(e.read_packed(&bytes, |b| b), Some(bytes.len()));
        assert_eq!(e.len(), 1);
        assert_eq!(e.chunks(), 1);
        assert_eq!(e.get(0, 31, 10, 31), Some(5));
        let mut out = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut out);
        assert_eq!(n, 2 + CHUNK_REC + WORLD_BOX_REC);
        assert!(n < bytes.len());
    }

    #[test]
    fn random_ops_match_a_flat_cell_map() {
        use std::collections::HashMap;
        let mut e = Box::new(Edits::new());
        let mut map: HashMap<(u8, i32, i32, i32), u8> = HashMap::new();
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed
        };
        for _ in 0..3000 {
            let dim = (next() % 2) as u8;
            let x = (next() % 48) as i32 - 16;
            let z = (next() % 48) as i32 - 16;
            let y = (next() % 24) as i32 + 4;
            let b = (next() % 6) as u8 + 1;
            match next() % 10 {
                0 => {
                    let cx = x >> 4;
                    let cz = z >> 4;
                    let removed = e.clear_chunk(dim, cx, cz);
                    let mut expect = 0usize;
                    map.retain(|&(d, mx, my, mz), _| {
                        let keep = !(d == dim && (mx >> 4) == cx && (mz >> 4) == cz);
                        if !keep {
                            let _ = my;
                            expect += 1;
                        }
                        keep
                    });
                    assert_eq!(removed, expect);
                }
                1 => {
                    let cx = x >> 4;
                    let cz = z >> 4;
                    // Terrain base is 1 everywhere: sync drops block-1 cells in
                    // this chunk only.
                    let dropped = e.sync_chunk(dim, cx, cz, |_, b| b != 1);
                    let mut expect = 0usize;
                    map.retain(|&(d, mx, _my, mz), &mut b| {
                        let hit = d == dim && (mx >> 4) == cx && (mz >> 4) == cz && b == 1;
                        if hit {
                            expect += 1;
                        }
                        !hit
                    });
                    assert_eq!(dropped, expect);
                }
                _ => {
                    let ok = e.record(dim, x, y, z, b);
                    if ok {
                        map.insert((dim, x, y, z), b);
                    }
                }
            }
        }
        for (&(d, x, y, z), &b) in &map {
            assert_eq!(e.get(d, x, y, z), Some(b), "at {d} {x} {y} {z}");
        }
        let mut seen = 0usize;
        e.for_each(|d, x, y, z, b| {
            assert_eq!(map.get(&(d, x, y, z)), Some(&b), "extra at {d} {x} {y} {z}");
            seen += 1;
        });
        assert_eq!(seen, map.len());
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        for (&(d, x, y, z), &b) in &map {
            assert_eq!(back.get(d, x, y, z), Some(b));
        }
    }

    #[test]
    fn diagonal_lines_are_one_record_in_all_orientations() {
        // Horizontal diagonal (x+, z+).
        let mut e = Box::new(Edits::new());
        for i in 0..10 {
            assert!(e.record(0, i, 5, i, 3));
        }
        assert_eq!(e.len(), 1);
        for i in 0..10 {
            assert_eq!(e.get(0, i, 5, i), Some(3));
        }
        assert_eq!(e.get(0, 10, 5, 10), None);
        let rec = e.get_rec(e.dim_start(0));
        assert!(rec.line && volume(&rec) == 10);

        // Horizontal diagonal with opposite z slope, placed in reverse.
        let mut e = Box::new(Edits::new());
        for i in (0..9).rev() {
            assert!(e.record(0, i, 7, 12 - i, 4));
        }
        assert_eq!(e.len(), 1);
        for i in 0..9 {
            assert_eq!(e.get(0, i, 7, 12 - i), Some(4));
        }
        assert!(e.get_rec(0).line);

        // 3D diagonal (x+, y+, z-).
        let mut e = Box::new(Edits::new());
        for i in 0..12 {
            assert!(e.record(1, -3 + i, 1 + i, 8 - i, 9));
        }
        assert_eq!(e.len(), 1);
        for i in 0..12 {
            assert_eq!(e.get(1, -3 + i, 1 + i, 8 - i), Some(9));
        }

        // Vertical-plane diagonal (z+, y-) at fixed x.
        let mut e = Box::new(Edits::new());
        for i in 0..8 {
            assert!(e.record(2, 4, 20 - i, -6 + i, 6));
        }
        assert_eq!(e.len(), 1);
        for i in 0..8 {
            assert_eq!(e.get(2, 4, 20 - i, -6 + i), Some(6));
        }

        // Axis-aligned runs are still boxes, not lines.
        let mut e = Box::new(Edits::new());
        for i in 0..8 {
            assert!(e.record(0, i, 5, 5, 2));
        }
        assert_eq!(e.len(), 1);
        assert!(!e.get_rec(0).line);
    }

    #[test]
    fn overwriting_a_line_splits_or_trims_it() {
        let mut e = Box::new(Edits::new());
        for i in 0..9 {
            assert!(e.record(0, i, 10, i, 3));
        }
        assert_eq!(e.len(), 1);
        // Overwrite a middle cell: two line segments plus the new box.
        assert!(e.record(0, 4, 10, 4, 8));
        assert_eq!(e.len(), 3);
        for i in 0..9 {
            assert_eq!(e.get(0, i, 10, i), Some(if i == 4 { 8 } else { 3 }));
        }
        // Restore the middle cell: collapses back to one line.
        assert!(e.record(0, 4, 10, 4, 3));
        assert_eq!(e.len(), 1);
        assert!(e.get_rec(0).line);
        // Same block is a no-op; overwriting the endpoint trims one piece.
        assert!(e.record(0, 0, 10, 0, 3));
        assert_eq!(e.len(), 1);
        assert!(e.record(0, 0, 10, 0, 5));
        assert_eq!(e.len(), 2);
        assert_eq!(e.get(0, 0, 10, 0), Some(5));
        assert_eq!(e.get(0, 1, 10, 1), Some(3));
    }

    #[test]
    fn chunk_clear_and_sync_clip_diagonal_lines() {
        let mut e = Box::new(Edits::new());
        // A 20-cell diagonal through chunks (-1,-1), (0,0), (1,1).
        for i in -2..18 {
            assert!(e.record(0, i, 9, i, 3));
        }
        assert_eq!(e.len(), 1);
        let removed = e.clear_chunk(0, 0, 0);
        assert_eq!(removed, 16);
        assert!(e.len() <= 2);
        for i in -2..18 {
            let want = if (0..16).contains(&i) { None } else { Some(3) };
            assert_eq!(e.get(0, i, 9, i), want, "cell {i}");
        }
        // Sync drops block-3 cells from chunk (1,1), leaving the (-1,-1) side.
        let mut e2 = Box::new(Edits::new());
        for i in -2..18 {
            assert!(e2.record(0, i, 9, i, 3));
        }
        let dropped = e2.sync_chunk(0, 1, 1, |_, _| false);
        assert_eq!(dropped, 2);
        for i in -2..18 {
            let want = if (16..18).contains(&i) { None } else { Some(3) };
            assert_eq!(e2.get(0, i, 9, i), want, "cell {i}");
        }
    }

    #[test]
    fn compact_air_reboxes_random_leaf_air_into_one_box() {
        let mut cells = Vec::new();
        for y in 10..14 {
            for z in 2..7 {
                for x in 2..7 {
                    cells.push((x, y, z));
                }
            }
        }
        let mut seed = 12345u32;
        let mut i = cells.len() - 1;
        while i > 0 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let j = seed as usize % (i + 1);
            cells.swap(i, j);
            i -= 1;
        }
        let mut e = Box::new(Edits::new());
        for &(x, y, z) in &cells {
            assert!(e.record(0, x, y, z, 0));
        }
        let before = e.len();
        assert!(before > 10, "expected fragmented random fill, got {before}");
        // Add a stone slab and a non-AIR line that must survive untouched.
        for x in 10..15 {
            assert!(e.record(0, x, 20, 10, 3));
        }
        assert!(e.record(0, 10, 30, 10, 4));
        assert!(e.record(0, 11, 31, 11, 4));
        let protected_before = e.set_protected(0, 0, 0, true);
        assert!(protected_before);
        let saved = e.compact_air();
        assert!(saved >= before - 1);
        assert_eq!(e.len(), 2 + 1); // one AIR box, one stone slab, one wood line
        for &(x, y, z) in &cells {
            assert_eq!(e.get(0, x, y, z), Some(0));
        }
        assert_eq!(e.get(0, 14, 20, 10), Some(3));
        assert_eq!(e.get(0, 11, 31, 11), Some(4));
        assert!(e.is_protected(0, 0, 0));
    }

    #[test]
    fn compact_air_is_a_no_op_when_nothing_improves() {
        let mut e = Box::new(Edits::new());
        assert!(e.record(0, 1, 5, 1, 0));
        assert!(e.record(0, 10, 5, 1, 0));
        assert!(e.record(0, 1, 5, 10, 0));
        let before = e.len();
        assert_eq!(e.compact_air(), 0);
        assert_eq!(e.len(), before);
        assert_eq!(e.get(0, 1, 5, 1), Some(0));
        assert_eq!(e.get(0, 10, 5, 1), Some(0));
        assert_eq!(e.get(0, 1, 5, 10), Some(0));
    }

    #[test]
    fn direct_packed_load_matches_the_full_reader() {
        let mut e = Box::new(Edits::new());
        for i in 0..300i32 {
            let b = 1 + (i % 90) as u8;
            match i % 4 {
                0 => { e.record(0, i * 5 % 300 - 150, i % 50, i * 7 % 300 - 150, b); }
                1 => { e.record(1, i * 3 % 120 - 60, i % 40, i * 11 % 120 - 60, b); }
                2 => { e.record(2, i % 20, i % 30, i % 20, b); }
                _ => {
                    for k in 0..8 {
                        e.record(0, i + k, 10, i, b);
                    }
                }
            }
        }
        // A diagonal line record too.
        for k in 0..16 {
            e.record(0, k - 8, 20, k - 8, 7);
        }
        e.set_protected(0, 2, 2, true);
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        let mut a = Box::new(Edits::new());
        assert_eq!(a.read_packed(&buf[..n], |b| b), Some(n));
        let mut b = Box::new(Edits::new());
        assert_eq!(b.read_packed_direct(&buf[..n], |b| b), Some(n));
        assert_eq!(b.len(), e.len());
        assert_eq!(b.chunks(), e.chunks());
        assert!(b.is_protected(0, 2, 2));
        e.for_each(|d, x, y, z, blk| {
            assert_eq!(b.get(d, x, y, z), Some(blk), "at {d} {x} {y} {z}");
        });
    }

    #[test]
    fn packed_lines_round_trip_and_old_single_cells_merge_on_load() {
        let mut e = Box::new(Edits::new());
        for i in 0..20 {
            assert!(e.record(0, i - 4, 12, i - 4, 3));
        }
        assert_eq!(e.len(), 1);
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_packed(&mut buf);
        assert_eq!(n, 2 + CHUNK_REC + WORLD_BOX_REC);
        assert_eq!(Edits::validate_packed(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_packed(&buf[..n], |b| b), Some(n));
        assert_eq!(back.len(), 1);
        assert!(back.get_rec(0).line);
        for i in 0..20 {
            assert_eq!(back.get(0, i - 4, 12, i - 4), Some(3));
        }
        // Old v22 chunk of eight diagonal single-cell records: loads and
        // compresses into one line.
        let mut old = Vec::new();
        old.extend_from_slice(&1u16.to_le_bytes()); // chunk count
        old.push(0); // dim
        old.extend_from_slice(&0i16.to_le_bytes()); // cx
        old.extend_from_slice(&0i16.to_le_bytes()); // cz
        old.extend_from_slice(&8u16.to_le_bytes()); // records
        for i in 0..8u16 {
            let idx = encode(i as usize, 5, i as usize);
            old.extend_from_slice(&idx.to_le_bytes());
            old.push(3);
        }
        assert_eq!(Edits::validate_packed(&old), Some(old.len()));
        let mut loaded = Box::new(Edits::new());
        assert_eq!(loaded.read_packed(&old, |b| b), Some(old.len()));
        assert_eq!(loaded.len(), 1);
        assert!(loaded.get_rec(0).line);
        for i in 0..8 {
            assert_eq!(loaded.get(0, i, 5, i), Some(3));
        }
    }


    #[test]
    fn sync_can_drop_interior_line_cells_and_leave_the_rest() {
        let mut e = Box::new(Edits::new());
        for i in 0..12 {
            assert!(e.record(0, i, 8, i, 3));
        }
        assert_eq!(e.len(), 1);
        let dropped = e.sync_chunk(0, 0, 0, |idx, _| {
            let lx = (idx & 15) as i32;
            let lz = ((idx >> 4) & 15) as i32;
            // Keep all but the cells at x=4 and x=7 (idx local x == lx).
            !(lx == 4 || (lx == 7 && lz == 7))
        });
        assert_eq!(dropped, 2);
        for i in 0..12 {
            let want = if i == 4 || i == 7 { None } else { Some(3) };
            assert_eq!(e.get(0, i, 8, i), want, "cell {i}");
        }
    }

    #[test]
    fn legacy_card_layout_still_expands_lines() {
        let mut e = Box::new(Edits::new());
        for i in 0..6 {
            assert!(e.record(0, 2 + i, 11, 3 + i, 4));
        }
        assert_eq!(e.len(), 1);
        let mut buf = vec![0u8; CARD_MAX];
        let n = e.write_card(&mut buf);
        assert_eq!(n, e.card_bytes());
        assert_eq!(Edits::validate_card(&buf[..n]), Some(n));
        let mut back = Box::new(Edits::new());
        assert_eq!(back.read_card(&buf[..n], |b| b), Some(n));
        for i in 0..6 {
            assert_eq!(back.get(0, 2 + i, 11, 3 + i), Some(4));
        }
    }

    #[test]
    fn has_room_for_a_cell_inside_an_existing_box_or_line() {
        let mut e = Box::new(Edits::new());
        // A box whose x and z coordinates differ: replacing a cell inside it
        // needs no new slot and must not be mistaken for the edit limit.
        assert!(e.record(0, 2, 7, 9, 3));
        assert!(e.record(0, 3, 7, 9, 3));
        assert_eq!(e.len(), 1);
        assert!(e.has_room_for(0, 2, 7, 9));
        assert!(e.record(0, 2, 7, 9, 5));
        assert_eq!(e.get(0, 2, 7, 9), Some(5));
        // Same for a diagonal line (x and z both differ from each other).
        let mut l = Box::new(Edits::new());
        for i in 0..6 {
            assert!(l.record(0, i + 2, 4, i + 5, 3));
        }
        assert_eq!(l.len(), 1);
        assert!(l.has_room_for(0, 4, 4, 7));
        assert!(l.record(0, 4, 4, 7, 5));
        assert_eq!(l.get(0, 4, 4, 7), Some(5));
    }
}
