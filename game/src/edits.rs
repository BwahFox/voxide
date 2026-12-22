//! The player's edits to the world: what differs from the seeded terrain.
//!
//! Edits are stored as disjoint axis-aligned boxes in world coordinates, one
//! record per box. A wall, floor, line or cuboid that crosses chunk borders
//! stays one record. The edit limit is still exactly `CAP = 4096` records; the
//! record encoding is 8 bytes (two u32 words) so that a box can cover up to 128
//! blocks (8 chunks) per horizontal axis and world coordinates span
//! -16384..=16383 blocks.
//!
//! Records are grouped in RAM by dimension and sorted by home chunk (the
//! chunk holding the box's minimum corner), then by minimum cell. Lookups use
//! that order to scan only home chunks whose boxes can reach the target.
//!
//! The card layout is VOXS v22. It keeps the old chunk-grouped packed section
//! (single cells 3 B, x-runs 4 B, chunk-local boxes 5 B) and adds a 6 B
//! world-box record. Old v15-v21 packed saves still load.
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
/// A world-coordinate box record: tag u16, block u8, extents/y1 u24.
pub const WORLD_BOX_REC: usize = 6;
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
/// Largest extent (max - min) a box can hold on either horizontal axis.
const MAX_EXT: i32 = 127;

/// One decoded box. Coordinates are inclusive world block cells.
#[derive(Copy, Clone)]
struct Rec {
    x0: i32,
    z0: i32,
    x1: i32,
    z1: i32,
    y0: i32,
    y1: i32,
    blk: u8,
}

const EMPTY_REC: Rec = Rec {
    x0: 0,
    z0: 0,
    x1: 0,
    z1: 0,
    y0: 0,
    y1: 0,
    blk: 0,
};

pub struct Edits {
    // Two u32 words per record (8 B * CAP = 32 KiB). Fields:
    //   lo: x0 offset 15 | z0 offset 15 << 15 | y0 low 2 << 30
    //   hi: y0 high 4 | ex 7 << 4 | ez 7 << 11 | y1 6 << 18 | blk 8 << 24
    // x0/z0 are offset by -WORLD_MIN (-16384), ex/ez are extent 0..127.
    lo: [u32; CAP],
    hi: [u32; CAP],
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
fn volume(r: &Rec) -> usize {
    if r.x0 > r.x1 || r.y0 > r.y1 || r.z0 > r.z1 {
        return 0;
    }
    ((r.x1 - r.x0 + 1) as usize)
        * ((r.y1 - r.y0 + 1) as usize)
        * ((r.z1 - r.z0 + 1) as usize)
}

#[inline]
fn encodable(r: &Rec) -> bool {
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
fn key(r: &Rec) -> (i32, i32, i32, i32, i32) {
    (r.x0 >> 4, r.z0 >> 4, r.x0, r.z0, r.y0)
}

#[inline]
fn same_home(r: &Rec, hcx: i32, hcz: i32) -> bool {
    (r.x0 >> 4) == hcx && (r.z0 >> 4) == hcz
}

#[inline]
fn contains(r: &Rec, x: i32, y: i32, z: i32) -> bool {
    x >= r.x0 && x <= r.x1 && y >= r.y0 && y <= r.y1 && z >= r.z0 && z <= r.z1
}

#[inline]
fn overlaps_chunk(r: &Rec, cx: i32, cz: i32) -> bool {
    let x0 = cx * 16;
    let z0 = cz * 16;
    r.x1 >= x0 && r.x0 <= x0 + 15 && r.z1 >= z0 && r.z0 <= z0 + 15
}

/// Intersection of a box with one chunk, or None.
#[inline]
fn clipped_to_chunk(r: &Rec, cx: i32, cz: i32) -> Option<Rec> {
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
        })
    }
}

/// Partition `r` around one cell into at most six boxes.
#[inline(never)]
#[optimize(size)]
fn split_around_rec(r: &Rec, x: i32, y: i32, z: i32, out: &mut [Rec; 6]) -> usize {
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
/// cell of `r` not inside the chunk, in at most four boxes.
#[inline(never)]
#[optimize(size)]
fn subtract_chunk(r: &Rec, cx: i32, cz: i32, out: &mut [Rec; 4]) -> usize {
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
            dim_n: [0; 3],
            n: 0,
            held_back: 0,
            pcx: [0; CHUNKS],
            pcz: [0; CHUNKS],
            pdim: [0; CHUNKS],
            pn: 0,
            nck: 0,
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
        let ex = ((b >> 4) & 0x7F) as i32;
        let ez = ((b >> 11) & 0x7F) as i32;
        let y1 = ((b >> 18) & 0x3F) as i32;
        let blk = (b >> 24) as u8;
        Rec {
            x0,
            z0,
            x1: x0 + ex,
            z1: z0 + ez,
            y0,
            y1,
            blk,
        }
    }

    #[inline]
    fn put_rec(&mut self, i: usize, r: &Rec) {
        let xoff = (r.x0 - WORLD_MIN) as u32;
        let zoff = (r.z0 - WORLD_MIN) as u32;
        let ex = (r.x1 - r.x0) as u32;
        let ez = (r.z1 - r.z0) as u32;
        let y0 = r.y0 as u32;
        let y1 = r.y1 as u32;
        self.lo[i] = (xoff & 0x7FFF) | ((zoff & 0x7FFF) << 15) | ((y0 & 3) << 30);
        self.hi[i] = ((y0 >> 2) & 0xF)
            | ((ex & 0x7F) << 4)
            | ((ez & 0x7F) << 11)
            | ((y1 & 0x3F) << 18)
            | ((r.blk as u32) << 24);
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
        }
        self.n = n - 1;
        self.dim_n[dim as usize] -= 1;
    }

    fn insert_sorted(&mut self, dim: u8, r: &Rec) -> usize {
        let pos = self.lower_bound_rec(dim, r);
        self.insert_raw(dim, pos, r);
        pos
    }

    /// Find the box covering a cell. Home chunks are only searched where a
    /// box whose extent is at most MAX_EXT could have its minimum corner.
    fn find_box_idx(&self, dim: u8, x: i32, y: i32, z: i32) -> Option<usize> {
        if !(0..64).contains(&y) || x < WORLD_MIN || x > WORLD_MAX || z < WORLD_MIN || z > WORLD_MAX {
            return None;
        }
        let cx = x >> 4;
        let cz = z >> 4;
        let lo_hcx = (x - MAX_EXT) >> 4;
        let lo_hcz = (z - MAX_EXT) >> 4;
        let end = self.dim_end(dim);
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > cz {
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

    /// Merge record `idx` with any adjacent same-block box whose union is a box.
    #[inline(never)]
    #[optimize(size)]
    fn merge_at(&mut self, dim: u8, mut idx: usize) -> usize {
        loop {
            let r = self.get_rec(idx);
            let faces = [
                (r.x1 + 1, r.y0, r.z0),
                (r.x0 - 1, r.y0, r.z0),
                (r.x0, r.y1 + 1, r.z0),
                (r.x0, r.y0 - 1, r.z0),
                (r.x0, r.y0, r.z1 + 1),
                (r.x0, r.y0, r.z0 - 1),
            ];
            let mut found = None;
            let mut d = 0;
            while d < 6 {
                let (fx, fy, fz) = faces[d];
                d += 1;
                if let Some(j) = self.find_box_idx(dim, fx, fy, fz) {
                    if j == idx {
                        continue;
                    }
                    let o = self.get_rec(j);
                    if o.blk != r.blk {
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
                    };
                    if !encodable(&u) || volume(&u) != volume(&r) + volume(&o) {
                        continue;
                    }
                    found = Some((j, u));
                    break;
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
            if r.blk != b {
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
        let cell = Rec {
            x0: x,
            z0: z,
            x1: x,
            z1: z,
            y0: y,
            y1: y,
            blk: b,
        };
        if !self.placement_fits(dim, None, &[cell]) {
            return false;
        }
        let at = self.insert_sorted(dim, &cell);
        let _ = self.merge_at(dim, at);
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
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > cz {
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
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > cz {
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
        let mut hcx = lo_hcx;
        while hcx <= cx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let r = self.get_rec(i);
                if (r.x0 >> 4) != hcx || (r.z0 >> 4) > cz {
                    break;
                }
                if let Some(c) = clipped_to_chunk(&r, cx, cz) {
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

    /// Does `r` overlap any stored box in `dim`?
    fn overlaps_any(&self, dim: u8, r: &Rec) -> bool {
        let end = self.dim_end(dim);
        let lo_hcx = (r.x0 - MAX_EXT) >> 4;
        let hi_hcx = r.x1 >> 4;
        let lo_hcz = (r.z0 - MAX_EXT) >> 4;
        let hi_hcz = r.z1 >> 4;
        let mut hcx = lo_hcx;
        while hcx <= hi_hcx {
            let mut i = self.lower_bound_home(dim, hcx, lo_hcz);
            while i < end {
                let o = self.get_rec(i);
                if (o.x0 >> 4) != hcx || (o.z0 >> 4) > hi_hcz {
                    break;
                }
                if o.x0 <= r.x1
                    && r.x0 <= o.x1
                    && o.y0 <= r.y1
                    && r.y0 <= o.y1
                    && o.z0 <= r.z1
                    && r.z0 <= o.z1
                {
                    return true;
                }
                i += 1;
            }
            hcx += 1;
        }
        false
    }

    /// Insert a box read from a card. Disjoint boxes go in as one record and
    /// are merged with neighbours; overlapping boxes fall back to cell-by-cell
    /// last-write-wins, matching the old reader.
    fn load_box(&mut self, dim: u8, r: Rec) -> bool {
        if !encodable(&r) {
            return false;
        }
        if !self.overlaps_any(dim, &r) && self.placement_fits(dim, None, &[r]) {
            let at = self.insert_sorted(dim, &r);
            let _ = self.merge_at(dim, at);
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
                    let same_cx = (r.x1 >> 4) == hcx;
                    let same_cz = (r.z1 >> 4) == hcz;
                    if r.x0 == r.x1 && r.z0 == r.z1 && r.y0 == r.y1 {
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
                    let ex = (v & 0x7F) as i32;
                    let ez = ((v >> 7) & 0x7F) as i32;
                    let y1 = ((v >> 14) & 0x3F) as i32;
                    let lx = (lo & 15) as i32;
                    let lz = ((lo >> 4) & 15) as i32;
                    let y0 = ((lo >> 8) & 0x3F) as i32;
                    if y1 < y0 {
                        return None;
                    }
                    let x0 = cx * 16 + lx;
                    let z0 = cz * 16 + lz;
                    let rec = Rec {
                        x0,
                        z0,
                        x1: x0 + ex,
                        z1: z0 + ez,
                        y0,
                        y1,
                        blk: b,
                    };
                    if !encodable(&rec) {
                        return None;
                    }
                    if let Some(e) = edits.as_deref_mut() {
                        let rec = Rec {
                            blk: fix(rec.blk),
                            ..rec
                        };
                        if !e.load_box(dim, rec) {
                            return None;
                        }
                    }
                } else if tag & RUN != 0 {
                    let len = 1 + *src.get(at + 3)? as usize;
                    at += 4;
                    let first = (tag & !RUN) as usize;
                    if first + len > 64 * 256 {
                        return None;
                    }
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
                    };
                    if !encodable(&rec) {
                        return None;
                    }
                    if let Some(e) = edits.as_deref_mut() {
                        let rec = Rec {
                            blk: fix(rec.blk),
                            ..rec
                        };
                        if !e.load_box(dim, rec) {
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
                        if !e.record(dim, x, (idx >> 8) as i32, z, b) {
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
        Self::walk_packed(src, None, |b| b)
    }

    /// `read_card` for the packed layout.
    #[inline(never)]
    #[optimize(size)]
    pub fn read_packed(&mut self, src: &[u8], fix: fn(u8) -> u8) -> Option<usize> {
        Self::walk_packed(src, Some(self), fix)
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
        // 3D checkerboard: no two neighbouring cells share a block, so no boxes
        // merge and the store fills every record.
        for i in 0..CAP {
            let x = (i & 15) as i32;
            let z = ((i >> 4) & 15) as i32;
            let y = ((i >> 8) & 15) as i32;
            assert!(e.record(0, x, y, z, ((x + y + z) & 1) as u8));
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
}
