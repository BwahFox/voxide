//! The player's edits to the world: what differs from the seeded terrain.
//!
//! A chunk that leaves the loaded ring is thrown away and later generated again
//! from the seed, so this store is the only record a build has: it is replayed
//! onto every chunk as it is generated, and it is what the memory card saves.
//!
//! The store keeps edits grouped by chunk as disjoint axis-aligned boxes of one
//! block each. A single block is a 1-cell box; a straight line, wall or filled
//! volume of one block grows into one box and costs one storage slot. The
//! external API still iterates the cells a box covers, so replay, lighting and
//! saves see ordinary block edits. A slot is charged against `CAP` when the
//! store cannot represent an edit without exceeding the fixed table.
//!
//! An edit is the cell's whole byte (bstate.rs), so a door's swing or a lever's
//! switch is saved the same way a placed block is. Last write wins per position.
//!
//! A chunk can also be marked protected: a safeguard for RESET CHUNK, so a
//! valued build is not erased by accident. The flag is saved with the chunk
//! and survives reloads; the reset screen can remove it.
//!
//! Plain data with no dependencies, so the host tests include this file as it is.

/// Edit records (boxes) held at once.
pub const CAP: usize = 4096;
/// Chunks that can hold edits at once.
pub const CHUNKS: usize = 256;
const _: () = assert!(CHUNKS <= 1 + u8::MAX as usize);
const CK_SLOTS: usize = 2 * CHUNKS;

/// The legacy card record sizes: a chunk header, then a record per cell.
pub const CHUNK_REC: usize = 7;
pub const EDIT_REC: usize = 3;
/// A box record on the packed v21 card: tag u16, block u8, max cell u16.
pub const BOX_REC: usize = 5;
/// Top bits of a packed record's cell tag: a run of cells, or a box.
const RUN: u16 = 0x8000;
const BOX: u16 = 0x4000;
/// Top bit of a chunk's record count: this chunk is protected from RESET CHUNK.
/// The count itself never exceeds `CAP` (4,096), so the bit is free.
const PROTECTED: u16 = 0x8000;

pub struct Edits {
    // A chunk's records are disjoint boxes, sorted by their minimum cell, each
    // holding one block. lo/hi encode (y << 8 | z << 4 | x) min/max per axis.
    lo: [u16; CAP],
    hi: [u16; CAP],
    blk: [u8; CAP],
    n: usize,
    /// Entries of `CAP` this load of the store may not use. Zero is all of it,
    /// so that an empty store stays all zeroes.
    pub held_back: usize,
    // Per chunk: where it is, where its records start in the arrays and how
    // many it holds.
    cx: [i16; CHUNKS],
    cz: [i16; CHUNKS],
    dim: [u8; CHUNKS],
    start: [u16; CHUNKS],
    /// Records in the chunk, with `PROTECTED` in the top bit when the chunk is
    /// flagged so RESET CHUNK leaves it alone.
    cnt: [u16; CHUNKS],
    nck: usize,
    // Open-addressed index of chunks by position (value = index + 1, 0 empty).
    ck_hash: [u16; CK_SLOTS],
}

#[inline]
fn ck_slot(cx: i32, cz: i32, dim: u8) -> usize {
    let h = (cx as u32)
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add((cz as u32).wrapping_mul(0x85EB_CA6B))
        .wrapping_add((dim as u32).wrapping_mul(0xC2B2_AE35));
    (h >> 17) as usize & (CK_SLOTS - 1)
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
fn encode(x: usize, y: usize, z: usize) -> u16 {
    ((y as u16) << 8) | ((z as u16) << 4) | x as u16
}

#[inline]
fn volume(x0: usize, y0: usize, z0: usize, x1: usize, y1: usize, z1: usize) -> usize {
    (x1 - x0 + 1) * (y1 - y0 + 1) * (z1 - z0 + 1)
}

impl Edits {
    pub const fn new() -> Self {
        Self {
            lo: [0; CAP],
            hi: [0; CAP],
            blk: [0; CAP],
            n: 0,
            held_back: 0,
            cx: [0; CHUNKS],
            cz: [0; CHUNKS],
            dim: [0; CHUNKS],
            start: [0; CHUNKS],
            cnt: [0; CHUNKS],
            nck: 0,
            ck_hash: [0; CK_SLOTS],
        }
    }

    pub fn clear(&mut self) {
        self.n = 0;
        self.nck = 0;
        self.ck_hash = [0; CK_SLOTS];
    }

    /// Storage records in use.
    pub fn len(&self) -> usize {
        self.n
    }

    /// Storage records that can still be added.
    pub fn room(&self) -> usize {
        (CAP - self.held_back).saturating_sub(self.n)
    }

    pub fn chunks(&self) -> usize {
        self.nck
    }

    fn find_chunk(&self, cx: i32, cz: i32, dim: u8) -> Option<usize> {
        let mut s = ck_slot(cx, cz, dim);
        loop {
            let v = self.ck_hash[s] as usize;
            if v == 0 {
                return None;
            }
            let c = v - 1;
            if self.cx[c] as i32 == cx && self.cz[c] as i32 == cz && self.dim[c] == dim {
                return Some(c);
            }
            s = (s + 1) & (CK_SLOTS - 1);
        }
    }

    fn add_chunk(&mut self, cx: i32, cz: i32, dim: u8) -> Option<usize> {
        if self.nck >= CHUNKS {
            return None;
        }
        let c = self.nck;
        self.nck += 1;
        self.cx[c] = cx as i16;
        self.cz[c] = cz as i16;
        self.dim[c] = dim;
        self.start[c] = self.n as u16;
        self.cnt[c] = 0;
        let mut s = ck_slot(cx, cz, dim);
        while self.ck_hash[s] != 0 {
            s = (s + 1) & (CK_SLOTS - 1);
        }
        self.ck_hash[s] = (c + 1) as u16;
        Some(c)
    }

    #[inline]
    fn edits_in(&self, c: usize) -> usize {
        (self.cnt[c] & !PROTECTED) as usize
    }

    /// Position where a record with minimum cell `lo` belongs in chunk `ck`.
    fn insert_pos(&self, ck: usize, lo: u16) -> usize {
        let base = self.start[ck] as usize;
        let (mut a, mut b) = (base, base + self.edits_in(ck));
        while a < b {
            let mid = (a + b) / 2;
            if self.lo[mid] < lo {
                a = mid + 1;
            } else {
                b = mid;
            }
        }
        a
    }

    /// The box in `ck` covering (x, y, z), if any.
    #[inline(never)]
    #[optimize(size)]
    fn find_box(&self, ck: usize, x: usize, y: usize, z: usize) -> Option<usize> {
        let base = self.start[ck] as usize;
        let end = base + self.edits_in(ck);
        let mut i = base;
        while i < end {
            let (x0, y0, z0) = decode(self.lo[i]);
            let (x1, y1, z1) = decode(self.hi[i]);
            if x >= x0 && x <= x1 && y >= y0 && y <= y1 && z >= z0 && z <= z1 {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[inline(never)]
    #[optimize(size)]
    fn insert_box_at(&mut self, ck: usize, at: usize, lo: u16, hi: u16, b: u8) -> bool {
        if self.room() == 0 {
            return false;
        }
        let n = self.n;
        if at < n {
            self.lo.copy_within(at..n, at + 1);
            self.hi.copy_within(at..n, at + 1);
            self.blk.copy_within(at..n, at + 1);
        }
        self.lo[at] = lo;
        self.hi[at] = hi;
        self.blk[at] = b;
        self.n = n + 1;
        self.cnt[ck] += 1;
        let mut j = ck + 1;
        while j < self.nck {
            self.start[j] += 1;
            j += 1;
        }
        true
    }

    #[inline(never)]
    #[optimize(size)]
    fn remove_box_at(&mut self, ck: usize, at: usize) {
        let n = self.n;
        if at + 1 < n {
            self.lo.copy_within(at + 1..n, at);
            self.hi.copy_within(at + 1..n, at);
            self.blk.copy_within(at + 1..n, at);
        }
        self.n = n - 1;
        self.cnt[ck] -= 1;
        let mut j = ck + 1;
        while j < self.nck {
            self.start[j] -= 1;
            j += 1;
        }
    }

    /// Merge record `idx` with another box when their union is a box (same
    /// block, matching extents on two axes, touching on the third).
    #[inline(never)]
    #[optimize(size)]
    fn merge_at(&mut self, ck: usize, mut idx: usize) -> usize {
        loop {
            let i_lo = self.lo[idx];
            let i_hi = self.hi[idx];
            let b = self.blk[idx];
            let (ax0, ay0, az0) = decode(i_lo);
            let (ax1, ay1, az1) = decode(i_hi);
            let av = volume(ax0, ay0, az0, ax1, ay1, az1);
            let base = self.start[ck] as usize;
            let end = base + self.edits_in(ck);
            let mut found = None;
            let mut j = base;
            while j < end {
                if j != idx && self.blk[j] == b {
                    let (bx0, by0, bz0) = decode(self.lo[j]);
                    let (bx1, by1, bz1) = decode(self.hi[j]);
                    let (ux0, uy0, uz0) = (ax0.min(bx0), ay0.min(by0), az0.min(bz0));
                    let (ux1, uy1, uz1) = (ax1.max(bx1), ay1.max(by1), az1.max(bz1));
                    let bv = volume(bx0, by0, bz0, bx1, by1, bz1);
                    if volume(ux0, uy0, uz0, ux1, uy1, uz1) == av + bv {
                        found = Some((j, ux1, uy1, uz1));
                        break;
                    }
                }
                j += 1;
            }
            let Some((other, ux1, uy1, uz1)) = found else {
                return idx;
            };
            let keep = idx.min(other);
            let drop = idx.max(other);
            let new_lo = self.lo[keep].min(self.lo[drop]);
            self.lo[keep] = new_lo;
            self.hi[keep] = encode(ux1, uy1, uz1);
            self.remove_box_at(ck, drop);
            idx = keep;
        }
    }

    /// Grow an existing same-block box by one adjacent cell, when their union
    /// is still a box. This needs no new record, so it also works at `CAP`.
    #[inline(never)]
    #[optimize(size)]
    fn try_grow_box(&mut self, ck: usize, x: usize, y: usize, z: usize, b: u8) -> bool {
        let base = self.start[ck] as usize;
        let end = base + self.edits_in(ck);
        let mut i = base;
        while i < end {
            if self.blk[i] == b {
                let (x0, y0, z0) = decode(self.lo[i]);
                let (x1, y1, z1) = decode(self.hi[i]);
                let adjacent = (y >= y0 && y <= y1 && z >= z0 && z <= z1 && (x + 1 == x0 || x == x1 + 1))
                    || (x >= x0 && x <= x1 && z >= z0 && z <= z1 && (y + 1 == y0 || y == y1 + 1))
                    || (x >= x0 && x <= x1 && y >= y0 && y <= y1 && (z + 1 == z0 || z == z1 + 1));
                if adjacent {
                    let nx0 = x0.min(x);
                    let ny0 = y0.min(y);
                    let nz0 = z0.min(z);
                    let nx1 = x1.max(x);
                    let ny1 = y1.max(y);
                    let nz1 = z1.max(z);
                    // Only grow when the union of the box and this one cell is
                    // still a box: e.g. extending a 1-cell-wide run, not
                    // filling a whole new row/slab around a corner.
                    let (ox, oy, oz) = (x1 - x0 + 1, y1 - y0 + 1, z1 - z0 + 1);
                    let (ux, uy, uz) = (nx1 - nx0 + 1, ny1 - ny0 + 1, nz1 - nz0 + 1);
                    if ux * uy * uz != ox * oy * oz + 1 {
                        i += 1;
                        continue;
                    }
                    let (lo, hi) = (encode(nx0, ny0, nz0), encode(nx1, ny1, nz1));
                    if lo == self.lo[i] {
                        self.hi[i] = hi;
                        let _ = self.merge_at(ck, i);
                    } else {
                        self.remove_box_at(ck, i);
                        let at = self.insert_pos(ck, lo);
                        self.insert_box_at(ck, at, lo, hi, b);
                        let _ = self.merge_at(ck, at);
                    }
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// Partition `lo..hi` around one cell into at most six boxes.
    #[inline(never)]
    #[optimize(size)]
    fn split_around(lo: u16, hi: u16, x: usize, y: usize, z: usize, out: &mut [(u16, u16); 6]) -> usize {
        let (x0, y0, z0) = decode(lo);
        let (x1, y1, z1) = decode(hi);
        let mut n = 0usize;
        let mut push = |xa: usize, ya: usize, za: usize, xb: usize, yb: usize, zb: usize| {
            if xa <= xb && ya <= yb && za <= zb {
                out[n] = (encode(xa, ya, za), encode(xb, yb, zb));
                n += 1;
            }
        };
        if x > x0 {
            push(x0, y0, z0, x - 1, y1, z1);
        }
        if x < x1 {
            push(x + 1, y0, z0, x1, y1, z1);
        }
        if y > y0 {
            push(x, y0, z0, x, y - 1, z1);
        }
        if y < y1 {
            push(x, y + 1, z0, x, y1, z1);
        }
        if z > z0 {
            push(x, y, z0, x, y, z - 1);
        }
        if z < z1 {
            push(x, y, z + 1, x, y, z1);
        }
        n
    }

    /// Find `cell` in chunk `ck`'s boxes: the array position and whether a
    /// box covers it.
    pub fn split(x: i32, y: i32, z: i32) -> (i32, i32, u16) {
        let (cx, cz) = (x >> 4, z >> 4);
        let (lx, lz) = ((x & 15) as u16, (z & 15) as u16);
        (cx, cz, ((y as u16) << 8) | (lz << 4) | lx)
    }

    /// Would an edit at this cell fit? A cell inside a multi-cell box may need
    /// up to six slots to split that box around the new block.
    #[inline(never)]
    #[optimize(size)]
    pub fn has_room_for(&self, dim: u8, x: i32, y: i32, z: i32) -> bool {
        let (cx, cz, idx) = Self::split(x, y, z);
        let Some(ck) = self.find_chunk(cx, cz, dim) else {
            return self.room() > 0;
        };
        let (lx, ly, lz) = ((idx & 15) as usize, (idx >> 8) as usize, ((idx >> 4) & 15) as usize);
        let Some(pos) = self.find_box(ck, lx, ly, lz) else {
            return self.room() > 0;
        };
        let mut pieces = [(0u16, 0u16); 6];
        let np = Self::split_around(self.lo[pos], self.hi[pos], lx, ly, lz, &mut pieces);
        self.room() >= np
    }

    /// Record that the cell at (x, y, z) in `dim` now holds `b`. False when the
    /// store needs more slots than it has room for (an edit that needs no new
    /// slot always updates).
    #[inline(never)]
    #[optimize(size)]
    pub fn record(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) -> bool {
        if !(0..64).contains(&y) {
            return true;
        }
        let (cx, cz, idx) = Self::split(x, y, z);
        let (lx, ly, lz) = ((idx & 15) as usize, (idx >> 8) as usize, ((idx >> 4) & 15) as usize);
        let ck = match self.find_chunk(cx, cz, dim) {
            Some(c) => c,
            None => {
                if self.room() == 0 {
                    return false;
                }
                match self.add_chunk(cx, cz, dim) {
                    Some(c) => c,
                    None => return false,
                }
            }
        };
        if let Some(pos) = self.find_box(ck, lx, ly, lz) {
            if self.blk[pos] == b {
                return true;
            }
            let old_lo = self.lo[pos];
            let old_hi = self.hi[pos];
            let old_b = self.blk[pos];
            let mut pieces = [(0u16, 0u16); 6];
            let np = Self::split_around(old_lo, old_hi, lx, ly, lz, &mut pieces);
            // Removing the old box frees its slot; the new cell plus `np`
            // survivor boxes need `np` more slots than the old box used.
            if self.room() < np {
                return false;
            }
            self.remove_box_at(ck, pos);
            let mut k = 0;
            while k < np {
                let (lo, hi) = pieces[k];
                let at = self.insert_pos(ck, lo);
                self.insert_box_at(ck, at, lo, hi, old_b);
                k += 1;
            }
            let lo = idx;
            let hi = idx;
            let at = self.insert_pos(ck, lo);
            self.insert_box_at(ck, at, lo, hi, b);
            let at = self.find_box(ck, lx, ly, lz).unwrap_or(at);
            self.merge_at(ck, at);
            return true;
        }
        if self.try_grow_box(ck, lx, ly, lz, b) {
            return true;
        }
        if self.room() == 0 {
            return false;
        }
        let lo = idx;
        let hi = idx;
        let at = self.insert_pos(ck, lo);
        if !self.insert_box_at(ck, at, lo, hi, b) {
            return false;
        }
        self.merge_at(ck, at);
        true
    }

    /// Drop empty chunk header and rebuild the open-addressed index.
    fn drop_chunk(&mut self, c: usize) {
        let tail = self.nck - c - 1;
        if tail > 0 {
            self.cx.copy_within(c + 1..self.nck, c);
            self.cz.copy_within(c + 1..self.nck, c);
            self.dim.copy_within(c + 1..self.nck, c);
            self.start.copy_within(c + 1..self.nck, c);
            self.cnt.copy_within(c + 1..self.nck, c);
        }
        self.nck -= 1;
        self.ck_hash = [0; CK_SLOTS];
        let mut k = 0;
        while k < self.nck {
            let mut s = ck_slot(self.cx[k] as i32, self.cz[k] as i32, self.dim[k]);
            while self.ck_hash[s] != 0 {
                s = (s + 1) & (CK_SLOTS - 1);
            }
            self.ck_hash[s] = (k + 1) as u16;
            k += 1;
        }
    }

    /// Reconcile one chunk's saved edits with the freshly generated chunk.
    /// Boxes whose every cell matches the terrain disappear; a mixed box is
    /// split around matching cells while there is room in the store, so a load
    /// can never overflow it. Returns the number of cells dropped.
    #[inline(never)]
    #[optimize(size)]
    pub fn sync_chunk<F: FnMut(u16, u8) -> bool>(
        &mut self,
        dim: u8,
        cx: i32,
        cz: i32,
        mut keep: F,
    ) -> usize {
        let Some(ck) = self.find_chunk(cx, cz, dim) else {
            return 0;
        };
        let base = self.start[ck] as usize;
        let mut dropped = 0usize;
        let mut i = 0usize;
        while i < self.edits_in(ck) {
            let pos = base + i;
            let b = self.blk[pos];
            let (x0, y0, z0) = decode(self.lo[pos]);
            let (x1, y1, z1) = decode(self.hi[pos]);
            let mut gone = None;
            let mut y = y0;
            while y <= y1 && gone.is_none() {
                let mut z = z0;
                while z <= z1 && gone.is_none() {
                    let mut x = x0;
                    while x <= x1 {
                        if !keep(encode(x, y, z), b) {
                            gone = Some((x, y, z));
                            break;
                        }
                        x += 1;
                    }
                    z += 1;
                }
                y += 1;
            }
            let Some((x, y, z)) = gone else {
                i += 1;
                continue;
            };
            let mut pieces = [(0u16, 0u16); 6];
            let np = Self::split_around(self.lo[pos], self.hi[pos], x, y, z, &mut pieces);
            // Removing this box frees its slot; the pieces need `np` slots, so
            // the store needs room for `np - 1` net new records.
            if np > self.room() + 1 {
                i += 1;
                continue;
            }
            self.remove_box_at(ck, pos);
            let mut k = 0;
            while k < np {
                let (lo, hi) = pieces[k];
                let at = self.insert_pos(ck, lo);
                self.insert_box_at(ck, at, lo, hi, b);
                k += 1;
            }
            dropped += 1;
            i = pos - base;
        }
        if self.edits_in(ck) == 0 {
            self.drop_chunk(ck);
        }
        dropped
    }

    /// Edit records held in one chunk.
    pub fn count_chunk(&self, dim: u8, cx: i32, cz: i32) -> usize {
        self.find_chunk(cx, cz, dim)
            .map_or(0, |c| self.edits_in(c))
    }

    /// Is this chunk protected from RESET CHUNK?
    #[inline(never)]
    #[optimize(size)]
    pub fn is_protected(&self, dim: u8, cx: i32, cz: i32) -> bool {
        self.find_chunk(cx, cz, dim)
            .is_some_and(|c| self.cnt[c] & PROTECTED != 0)
    }

    /// Set or clear the protection flag on a chunk that is in the store.
    #[inline(never)]
    #[optimize(size)]
    pub fn set_protected(&mut self, dim: u8, cx: i32, cz: i32, protect: bool) -> bool {
        let Some(c) = self.find_chunk(cx, cz, dim) else {
            return false;
        };
        if protect {
            self.cnt[c] |= PROTECTED;
        } else {
            self.cnt[c] &= !PROTECTED;
        }
        true
    }

    /// Remove every edit in one chunk and return how many records were freed.
    #[inline(never)]
    #[optimize(size)]
    pub fn clear_chunk(&mut self, dim: u8, cx: i32, cz: i32) -> usize {
        let Some(c) = self.find_chunk(cx, cz, dim) else {
            return 0;
        };
        let count = self.edits_in(c);
        if count == 0 {
            return 0;
        }
        let start = self.start[c] as usize;
        let end = start + count;
        let n = self.n;
        if end < n {
            self.lo.copy_within(end..n, start);
            self.hi.copy_within(end..n, start);
            self.blk.copy_within(end..n, start);
        }
        self.n = n - count;
        let tail = self.nck - c - 1;
        if tail > 0 {
            self.cx.copy_within(c + 1..self.nck, c);
            self.cz.copy_within(c + 1..self.nck, c);
            self.dim.copy_within(c + 1..self.nck, c);
            self.start.copy_within(c + 1..self.nck, c);
            self.cnt.copy_within(c + 1..self.nck, c);
        }
        self.nck -= 1;
        let mut j = c;
        while j < self.nck {
            self.start[j] -= count as u16;
            j += 1;
        }
        self.ck_hash = [0; CK_SLOTS];
        let mut k = 0;
        while k < self.nck {
            let mut s = ck_slot(self.cx[k] as i32, self.cz[k] as i32, self.dim[k]);
            while self.ck_hash[s] != 0 {
                s = (s + 1) & (CK_SLOTS - 1);
            }
            self.ck_hash[s] = (k + 1) as u16;
            k += 1;
        }
        count
    }

    /// The edit at a position, if there is one.
    #[inline(never)]
    #[optimize(size)]
    pub fn get(&self, dim: u8, x: i32, y: i32, z: i32) -> Option<u8> {
        let (cx, cz, idx) = Self::split(x, y, z);
        let ck = self.find_chunk(cx, cz, dim)?;
        let (lx, ly, lz) = ((idx & 15) as usize, (idx >> 8) as usize, ((idx >> 4) & 15) as usize);
        self.find_box(ck, lx, ly, lz).map(|i| self.blk[i])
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
        let Some(c) = self.find_chunk(cx, cz, dim) else {
            return;
        };
        let s = self.start[c] as usize;
        let e = s + self.edits_in(c);
        let mut i = s;
        while i < e {
            let b = self.blk[i];
            let (x0, y0, z0) = decode(self.lo[i]);
            let (x1, y1, z1) = decode(self.hi[i]);
            let mut y = y0;
            while y <= y1 {
                let mut z = z0;
                while z <= z1 {
                    let mut x = x0;
                    while x <= x1 {
                        f(x, y, z, b);
                        x += 1;
                    }
                    z += 1;
                }
                y += 1;
            }
            i += 1;
        }
    }

    /// Call `f(dim, chunk x, chunk z, records in the chunk)` and
    /// `g(min cell index, block)` for each record: the card's order.
    #[inline(never)]
    #[optimize(size)]
    pub fn for_each_chunk<F: FnMut(u8, i32, i32, usize), G: FnMut(u16, u8)>(
        &self,
        mut f: F,
        mut g: G,
    ) {
        let mut c = 0;
        while c < self.nck {
            let count = self.edits_in(c);
            f(
                self.dim[c],
                self.cx[c] as i32,
                self.cz[c] as i32,
                count,
            );
            let s = self.start[c] as usize;
            let mut i = s;
            while i < s + count {
                g(self.lo[i], self.blk[i]);
                i += 1;
            }
            c += 1;
        }
    }

    /// Every edited cell as world coordinates: `f(dim, x, y, z, block)`.
    #[inline(never)]
    #[optimize(size)]
    pub fn for_each<F: FnMut(u8, i32, i32, i32, u8)>(&self, mut f: F) {
        let mut c = 0;
        while c < self.nck {
            let s = self.start[c] as usize;
            let e = s + self.edits_in(c);
            let mut i = s;
            while i < e {
                let b = self.blk[i];
                let (x0, y0, z0) = decode(self.lo[i]);
                let (x1, y1, z1) = decode(self.hi[i]);
                let (bx, bz) = (self.cx[c] as i32 * 16, self.cz[c] as i32 * 16);
                let mut y = y0;
                while y <= y1 {
                    let mut z = z0;
                    while z <= z1 {
                        let mut x = x0;
                        while x <= x1 {
                            f(self.dim[c], bx + x as i32, y as i32, bz + z as i32, b);
                            x += 1;
                        }
                        z += 1;
                    }
                    y += 1;
                }
                i += 1;
            }
            c += 1;
        }
    }

    fn cell_count(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0;
        while i < self.n {
            let (x0, y0, z0) = decode(self.lo[i]);
            let (x1, y1, z1) = decode(self.hi[i]);
            n += volume(x0, y0, z0, x1, y1, z1);
            i += 1;
        }
        n
    }

    /// Bytes the legacy flat card layout needs for the represented cells.
    pub fn card_bytes(&self) -> usize {
        2 + self.nck * CHUNK_REC + self.cell_count() * EDIT_REC
    }

    /// Lay the edits out in the legacy flat cell layout, expanding boxes.
    /// New saves use `write_packed`; this remains for the v13-14 reader/tools.
    #[inline(never)]
    #[optimize(size)]
    pub fn write_card(&self, out: &mut [u8]) -> usize {
        let put16 = |o: &mut [u8], at: usize, v: u16| {
            o[at] = v as u8;
            o[at + 1] = (v >> 8) as u8;
        };
        put16(out, 0, self.nck as u16);
        let mut at = 2;
        let mut c = 0;
        while c < self.nck {
            out[at] = self.dim[c];
            put16(out, at + 1, self.cx[c] as u16);
            put16(out, at + 3, self.cz[c] as u16);
            let s = self.start[c] as usize;
            let e = s + self.edits_in(c);
            let mut cells = 0usize;
            let mut i = s;
            while i < e {
                let (x0, y0, z0) = decode(self.lo[i]);
                let (x1, y1, z1) = decode(self.hi[i]);
                cells += volume(x0, y0, z0, x1, y1, z1);
                i += 1;
            }
            put16(out, at + 5, cells as u16);
            at += CHUNK_REC;
            i = s;
            while i < e {
                let b = self.blk[i];
                let (x0, y0, z0) = decode(self.lo[i]);
                let (x1, y1, z1) = decode(self.hi[i]);
                let mut y = y0;
                while y <= y1 {
                    let mut z = z0;
                    while z <= z1 {
                        let mut x = x0;
                        while x <= x1 {
                            put16(out, at, encode(x, y, z));
                            out[at + 2] = b;
                            at += EDIT_REC;
                            x += 1;
                        }
                        z += 1;
                    }
                    y += 1;
                }
                i += 1;
            }
            c += 1;
        }
        at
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
}

// ---- v15+ packed card layout, now able to carry boxes (save version 21) ----
//
// Per chunk: dim u8, cx i16, cz i16, record count u16 (protected in its top
// bit). Each record is one of:
//   single cell  tag=cell (bits 15,14 clear), block u8                   3 B
//   x run        tag=cell|RUN, block u8, len-1 u8                      4 B
//   box          tag=min-cell|BOX, block u8, max-cell u16              5 B
// Old readers reject the BOX bit as an out-of-range cell; new readers still
// accept old single-cell and run records, so v15-v20 saves keep loading.

impl Edits {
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
        put16(out, 0, self.nck as u16);
        let mut c = 0usize;
        while c < self.nck {
            out[dst] = self.dim[c];
            put16(out, dst + 1, self.cx[c] as u16);
            put16(out, dst + 3, self.cz[c] as u16);
            let count_at = dst + 5;
            dst += CHUNK_REC;
            let s = self.start[c] as usize;
            let e = s + self.edits_in(c);
            let mut records = 0u16;
            let mut i = s;
            while i < e {
                let lo = self.lo[i];
                let hi = self.hi[i];
                let b = self.blk[i];
                let (x0, y0, z0) = decode(lo);
                let (x1, y1, z1) = decode(hi);
                if x0 == x1 && y0 == y1 && z0 == z1 {
                    put16(out, dst, lo);
                    out[dst + 2] = b;
                    dst += 3;
                } else if y0 == y1 && z0 == z1 && x1 > x0 {
                    put16(out, dst, lo | RUN);
                    out[dst + 2] = b;
                    out[dst + 3] = (x1 - x0) as u8;
                    dst += 4;
                } else {
                    put16(out, dst, lo | BOX);
                    out[dst + 2] = b;
                    put16(out, dst + 3, hi);
                    dst += BOX_REC;
                }
                records += 1;
                i += 1;
            }
            if self.cnt[c] & PROTECTED != 0 {
                records |= PROTECTED;
            }
            out[count_at] = records as u8;
            out[count_at + 1] = (records >> 8) as u8;
            c += 1;
        }
        dst
    }

    /// Check the packed layout. Old v15-v20 single-cell/run records and new
    /// v21 box records are both accepted; only the bytes' shape is checked
    /// here, not how many cells they represent.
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
                    let c = match e.find_chunk(cx, cz, dim) {
                        Some(c) => c,
                        None => e.add_chunk(cx, cz, dim)?,
                    };
                    e.cnt[c] |= PROTECTED;
                }
            }
            let mut r = 0;
            while r < records {
                let tag = get16(at)?;
                let b = *src.get(at + 2)?;
                if tag & RUN != 0 {
                    if tag & BOX != 0 {
                        return None;
                    }
                    let len = 1 + *src.get(at + 3)? as usize;
                    at += 4;
                    let first = (tag & !RUN) as usize;
                    if first + len > 64 * 256 {
                        return None;
                    }
                    if let Some(e) = edits.as_deref_mut() {
                        let b = fix(b);
                        for idx in first..first + len {
                            let x = cx * 16 + (idx & 15) as i32;
                            let z = cz * 16 + ((idx >> 4) & 15) as i32;
                            if !e.record(dim, x, (idx >> 8) as i32, z, b) {
                                return None;
                            }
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
                    if let Some(e) = edits.as_deref_mut() {
                        let b = fix(b);
                        let mut added = false;
                        // Fast path: disjoint box straight into the table.
                        if let Some(ck) = e.find_chunk(cx, cz, dim) {
                            let mut overlap = false;
                            let bs = e.start[ck] as usize;
                            let be = bs + e.edits_in(ck);
                            let mut k = bs;
                            while k < be {
                                let (ax0, ay0, az0) = decode(e.lo[k]);
                                let (ax1, ay1, az1) = decode(e.hi[k]);
                                if x0 <= ax1 && ax0 <= x1 && y0 <= ay1 && ay0 <= y1 && z0 <= az1 && az0 <= z1 {
                                    overlap = true;
                                    break;
                                }
                                k += 1;
                            }
                            if !overlap && e.room() > 0 {
                                let lo_ord = encode(x0, y0, z0);
                                let hi_ord = encode(x1, y1, z1);
                                let pos = e.insert_pos(ck, lo_ord);
                                added = e.insert_box_at(ck, pos, lo_ord, hi_ord, b);
                                if added {
                                    let at = e.merge_at(ck, pos);
                                    let _ = at;
                                }
                            }
                        }
                        if !added {
                            let mut y = y0;
                            while y <= y1 {
                                let mut z = z0;
                                while z <= z1 {
                                    let mut x = x0;
                                    while x <= x1 {
                                        let wx = cx * 16 + x as i32;
                                        let wz = cz * 16 + z as i32;
                                        if !e.record(dim, wx, y as i32, wz, b) {
                                            return None;
                                        }
                                        x += 1;
                                    }
                                    z += 1;
                                }
                                y += 1;
                            }
                        }
                    }
                } else {
                    let idx = tag as usize;
                    at += EDIT_REC;
                    if idx >= 64 * 256 {
                        return None;
                    }
                    if let Some(e) = edits.as_deref_mut() {
                        let b = fix(b);
                        let x = cx * 16 + (idx & 15) as i32;
                        let z = cz * 16 + ((idx >> 4) & 15) as i32;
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

/// The most bytes the edits can take on the packed card: every record a box.
pub const CARD_MAX: usize = 2 + CHUNKS * CHUNK_REC + CAP * BOX_REC;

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
        assert!(n < e.card_bytes() - 1024 * EDIT_REC * 3 / 4, "{n} bytes");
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
}
