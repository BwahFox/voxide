//! The player's edits to the world: what differs from the seeded terrain.
//!
//! A chunk that leaves the loaded ring is thrown away and later generated again
//! from the seed, so this store is the only record a build has: it is replayed
//! onto every chunk as it is generated, and it is what the memory card saves.
//!
//! The store keeps edits grouped by chunk, sorted by cell inside each chunk:
//! 3 bytes an edit in RAM instead of the old expanded chains and hash table,
//! so the world's 4,096 edits fit in about 14 KB. A chunk's
//! replay reads only its own run of the arrays; the card still gets the
//! chunk-grouped packed layout.
//!
//! An edit is the cell's whole byte (bstate.rs), so a door's swing or a lever's
//! switch is saved the same way a placed block is. Last write wins per position.
//! A change that leaves the block as it was is not stored, and replaying a
//! chunk drops any saved edit that already matches the freshly generated
//! terrain, freeing its slot and its bytes on the card.
//!
//! A chunk can also be marked protected: a safeguard for RESET CHUNK, so a
//! valued build is not erased by accident. The flag is saved with the chunk
//! and survives reloads; the reset screen can remove it.
//!
//! Plain data with no dependencies, so the host tests include this file as it is.

/// Edits held at once.
pub const CAP: usize = 4096;
/// Chunks that can hold edits at once.
pub const CHUNKS: usize = 256;
const _: () = assert!(CHUNKS <= 1 + u8::MAX as usize);
const CK_SLOTS: usize = 2 * CHUNKS;

/// The card record sizes: a chunk header, then a record per edit.
pub const CHUNK_REC: usize = 7;
pub const EDIT_REC: usize = 3;
/// Top bit of a chunk's edit count: this chunk is protected from RESET CHUNK.
/// The count itself never exceeds `CAP` (4,096), so the bit is free.
const PROTECTED: u16 = 0x8000;

pub struct Edits {
    // Edits grouped by chunk, in chunk-allocation order, each chunk sorted by
    // cell index (ly << 8 | lz << 4 | lx). Only the cell and block live per
    // edit; the chunk boundaries live in start/cnt.
    cell: [u16; CAP],
    blk: [u8; CAP],
    n: usize,
    /// Entries of `CAP` this load of the store may not use. Zero is all of it,
    /// so that an empty store stays all zeroes.
    pub held_back: usize,
    // Per chunk: where it is, where its edits start in the arrays and how many
    // it holds.
    cx: [i16; CHUNKS],
    cz: [i16; CHUNKS],
    dim: [u8; CHUNKS],
    start: [u16; CHUNKS],
    /// Edits in the chunk, with `PROTECTED` in the top bit when the chunk is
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

impl Edits {
    pub const fn new() -> Self {
        Self {
            cell: [0; CAP],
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

    pub fn len(&self) -> usize {
        self.n
    }

    /// Edits that can still be added.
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

    /// Find `cell` in chunk `ck`'s sorted run: its array position, or the
    /// position where a new edit belongs.
    fn find_cell(&self, ck: usize, cell: u16) -> (usize, bool) {
        let base = self.start[ck] as usize;
        let (mut lo, mut hi) = (base, base + self.edits_in(ck));
        while lo < hi {
            let mid = (lo + hi) / 2;
            let v = self.cell[mid];
            if v < cell {
                lo = mid + 1;
            } else if v > cell {
                hi = mid;
            } else {
                return (mid, true);
            }
        }
        (lo, false)
    }

    /// Chunk coordinates and chunk-local cell of a world position.
    #[inline]
    pub fn split(x: i32, y: i32, z: i32) -> (i32, i32, u16) {
        let (cx, cz) = (x >> 4, z >> 4);
        let (lx, lz) = ((x & 15) as u16, (z & 15) as u16);
        (cx, cz, ((y as u16) << 8) | (lz << 4) | lx)
    }

    /// Record that the cell at (x, y, z) in `dim` now holds `b`. False when the
    /// store has no room for a new entry (an existing one is always updated).
    pub fn record(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) -> bool {
        if !(0..64).contains(&y) {
            return true;
        }
        let (cx, cz, idx) = Self::split(x, y, z);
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
        let (pos, found) = self.find_cell(ck, idx);
        if found {
            self.blk[pos] = b;
            return true;
        }
        if self.room() == 0 {
            return false;
        }
        let n = self.n;
        if pos < n {
            self.cell.copy_within(pos..n, pos + 1);
            self.blk.copy_within(pos..n, pos + 1);
        }
        self.cell[pos] = idx;
        self.blk[pos] = b;
        self.n = n + 1;
        self.cnt[ck] += 1;
        let mut j = ck + 1;
        while j < self.nck {
            self.start[j] += 1;
            j += 1;
        }
        true
    }

    /// Drop an empty chunk header and rebuild the open-addressed index.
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

    /// Reconcile one chunk's saved edits with the freshly generated chunk:
    /// `keep(cell, block)` returns false for an edit that already matches the
    /// terrain. Drops those entries, their bytes on the card, and an emptied
    /// chunk header; returns the number dropped.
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
        let start = self.start[ck] as usize;
        let count = self.edits_in(ck);
        let mut kept = 0usize;
        let mut i = 0usize;
        while i < count {
            let pos = start + i;
            let cell = self.cell[pos];
            let b = self.blk[pos];
            if keep(cell, b) {
                let dst = start + kept;
                if dst != pos {
                    self.cell[dst] = cell;
                    self.blk[dst] = b;
                }
                kept += 1;
            }
            i += 1;
        }
        let removed = count - kept;
        if removed > 0 {
            let n = self.n;
            if start + count < n {
                self.cell.copy_within(start + count..n, start + kept);
                self.blk.copy_within(start + count..n, start + kept);
            }
            self.cnt[ck] = kept as u16;
            self.n = n - removed;
            let mut j = ck + 1;
            while j < self.nck {
                self.start[j] -= removed as u16;
                j += 1;
            }
            if kept == 0 {
                self.drop_chunk(ck);
            }
        }
        removed
    }

    /// Edits held in one chunk, for the reset-chunk confirmation.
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

    /// Remove every edit in one chunk and return how many were freed.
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
            self.cell.copy_within(end..n, start);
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
    pub fn get(&self, dim: u8, x: i32, y: i32, z: i32) -> Option<u8> {
        let (cx, cz, idx) = Self::split(x, y, z);
        let ck = self.find_chunk(cx, cz, dim)?;
        let (pos, found) = self.find_cell(ck, idx);
        if found {
            Some(self.blk[pos])
        } else {
            None
        }
    }

    /// Call `f(local x, y, z, block)` for each edit of one chunk.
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
            let idx = self.cell[i] as usize;
            f(idx & 15, idx >> 8, (idx >> 4) & 15, self.blk[i]);
            i += 1;
        }
    }

    /// Call `f(dim, chunk x, chunk z, edits in the chunk)` for each chunk, and
    /// `g(cell index, block)` for each of its edits: the card's order.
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
                g(self.cell[i], self.blk[i]);
                i += 1;
            }
            c += 1;
        }
    }

    /// Every edit as world coordinates: `f(dim, x, y, z, block)`.
    pub fn for_each<F: FnMut(u8, i32, i32, i32, u8)>(&self, mut f: F) {
        let mut c = 0;
        while c < self.nck {
            let s = self.start[c] as usize;
            let e = s + self.edits_in(c);
            let mut i = s;
            while i < e {
                let idx = self.cell[i] as i32;
                f(
                    self.dim[c],
                    self.cx[c] as i32 * 16 + (idx & 15),
                    idx >> 8,
                    self.cz[c] as i32 * 16 + ((idx >> 4) & 15),
                    self.blk[i],
                );
                i += 1;
            }
            c += 1;
        }
    }

    /// Bytes the card needs for the current edits.
    pub fn card_bytes(&self) -> usize {
        2 + self.nck * CHUNK_REC + self.n * EDIT_REC
    }

    /// Lay the edits out for the card in `out` (at least `card_bytes` long):
    /// a u16 chunk count, then per chunk its dimension u8, x i16, z i16 and
    /// edit count u16 followed by each edit's cell u16 and block u8, all
    /// little-endian. Returns the bytes written.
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
            put16(out, at + 5, self.edits_in(c) as u16);
            at += CHUNK_REC;
            let s = self.start[c] as usize;
            let e = s + self.edits_in(c);
            let mut i = s;
            while i < e {
                put16(out, at, self.cell[i]);
                out[at + 2] = self.blk[i];
                at += EDIT_REC;
                i += 1;
            }
            c += 1;
        }
        at
    }

    /// Check the bytes of a card layout without keeping anything: their length
    /// if they are whole and fit the store (chunk count, edits in all, cells in
    /// range), else None. A load asks first, so a damaged file changes nothing.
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

    /// Read what `write_card` wrote, adding to this store (blocks go through
    /// `fix`, which maps a saved id to the cell it is now). None, with the store
    /// possibly part filled, if the bytes are short, name a cell outside a
    /// chunk, or do not fit.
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

/// Top bit of a packed record's cell: a length byte follows the block.
const RUN: u16 = 0x8000;

impl Edits {
    /// `write_card` with each chunk's edits sorted by cell and neighbours of
    /// one block joined (version 14). A record is a cell u16 and a block u8; a
    /// run sets the cell's top bit and adds the length less one. A run stands
    /// for two or more edits in 4 bytes, so this is never longer than
    /// `write_card`, and it packs in place: `out` needs no scratch. From save
    /// version 20 the chunk's record count carries the protected flag in its
    /// top bit.
    #[inline(never)]
    #[optimize(size)]
    pub fn write_packed(&self, out: &mut [u8]) -> usize {
        let end = self.write_card(out);
        let cell = |o: &[u8], at: usize| o[at] as u16 | (o[at + 1] as u16) << 8;
        let (mut src, mut dst) = (2, 2);
        let mut c = 0usize;
        while src < end {
            let n = cell(out, src + 5) as usize;
            out.copy_within(src..src + 5, dst);
            let count_at = dst + 5;
            src += CHUNK_REC;
            dst += CHUNK_REC;
            // Shell sort of the 3-byte records, by cell.
            let mut gap = n / 2;
            while gap > 0 {
                let mut i = gap;
                while i < n {
                    let at = src + i * EDIT_REC;
                    let rec = [out[at], out[at + 1], out[at + 2]];
                    let key = cell(out, at);
                    let mut j = i;
                    while j >= gap && cell(out, src + (j - gap) * EDIT_REC) > key {
                        let from = src + (j - gap) * EDIT_REC;
                        out.copy_within(from..from + EDIT_REC, src + j * EDIT_REC);
                        j -= gap;
                    }
                    out[src + j * EDIT_REC..][..EDIT_REC].copy_from_slice(&rec);
                    i += 1;
                }
                gap /= 2;
            }
            let (mut i, mut records) = (0, 0u16);
            while i < n {
                let at = src + i * EDIT_REC;
                let (first, b) = (cell(out, at), out[at + 2]);
                let mut len = 1;
                while len < 256
                    && i + len < n
                    && out[at + len * EDIT_REC + 2] == b
                    && cell(out, at + len * EDIT_REC) == first + len as u16
                {
                    len += 1;
                }
                let tag = if len > 1 { first | RUN } else { first };
                out[dst] = tag as u8;
                out[dst + 1] = (tag >> 8) as u8;
                out[dst + 2] = b;
                dst += EDIT_REC;
                if len > 1 {
                    out[dst] = (len - 1) as u8;
                    dst += 1;
                }
                records += 1;
                i += len;
            }
            if self.cnt[c] & PROTECTED != 0 {
                records |= PROTECTED;
            }
            out[count_at] = records as u8;
            out[count_at + 1] = (records >> 8) as u8;
            src += n * EDIT_REC;
            c += 1;
        }
        dst
    }

    /// Walk the bytes of `write_packed`, reading the edits into `edits` when
    /// given: their length, or None if they are short, out of range, hold more
    /// than the store does, or `edits` runs out of room. The protected flag
    /// rides in the top bit of the chunk's record count (save version 20);
    /// older files have that bit clear.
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
        let (mut at, mut total) = (2, 0);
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
                at += EDIT_REC;
                let mut len = 1;
                if tag & RUN != 0 {
                    len += *src.get(at)? as usize;
                    at += 1;
                }
                let first = (tag & !RUN) as usize;
                total += len;
                if first + len > 64 * 256 || total > CAP {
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

/// The most bytes the edits can take on the card.
pub const CARD_MAX: usize = 2 + CHUNKS * CHUNK_REC + CAP * EDIT_REC;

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
    fn it_holds_far_more_than_the_old_log_and_says_when_full() {
        let mut e = Box::new(Edits::new());
        // 4,000 edits spread over a few hundred chunks, then to the cap.
        for i in 0..CAP as i32 {
            let (x, z) = ((i % 160) * 3 - 200, (i / 160) * 2 - 90);
            assert!(
                e.record(0, x, 20 + i % 30, z, 1 + (i % 100) as u8),
                "edit {i}"
            );
        }
        assert_eq!(e.len(), CAP);
        assert!(!e.record(0, 1000, 5, 1000, 1), "a new position needs room");
        // An existing position still updates.
        assert!(e.record(0, -200, 20, -90, 77));
        assert_eq!(e.get(0, -200, 20, -90), Some(77));
    }

    #[test]
    fn totals_match_between_the_chains_and_the_walk() {
        let mut e = Box::new(Edits::new());
        for i in 0..3000i32 {
            // A few dozen chunks per dimension, as a world with builds in it.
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
        assert_eq!(by_edit, e.len());
        assert!(
            e.card_bytes() < e.len() * 8,
            "{} bytes for {} edits",
            e.card_bytes(),
            e.len()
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
        // Short, and a cell outside the chunk.
        assert_eq!(Edits::validate_card(&buf[..n]), Some(n));
        assert_eq!(Edits::validate_card(&buf[..n - 1]), None);
        let mut again = Box::new(Edits::new());
        assert_eq!(again.read_card(&buf[..n - 1], |b| b), None);
        let mut bad = buf[..n].to_vec();
        bad[2 + 5] = 255;
        bad[2 + 6] = 255; // first chunk claims 65,535 edits
        assert_eq!(Box::new(Edits::new()).read_card(&bad, |b| b), None);
        assert_eq!(Edits::validate_card(&bad), None);
    }

    #[test]
    fn packed_edits_round_trip_and_shrink_runs() {
        let mut e = Box::new(Edits::new());
        // A 32 x 32 floor, newest first and across chunks, plus scattered cells.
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
        for i in 0..CAP as i32 {
            assert!(e.record(0, i % 16, i / 256, i / 16 % 16, (i % 2) as u8));
        }
        let mut buf = vec![0u8; CARD_MAX];
        assert_eq!(e.write_packed(&mut buf), e.card_bytes());
    }

    #[test]
    fn a_held_back_store_fills_early_and_fits_a_block() {
        let mut e = Box::new(Edits::new());
        e.held_back = CAP - 2000;
        // 256 chunks, the most chunk headers, and no two cells alike in a row.
        for i in 0..2000i32 {
            assert!(e.record(1, (i % 256) * 16, i / 256, 0, 1));
        }
        assert!(!e.record(1, 1, 60, 1, 1));
        assert!(e.record(1, 0, 0, 0, 2), "a cell already held still changes");
        // Behind the region file's header, with the card's 256 bytes on top.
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
        // Chunk A first, then chunk B, then an earlier cell back in A.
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
        // A whole redundant chunk loses its header and returns its room.
        let dropped = e.sync_chunk(0, 1, 0, |_, _| false);
        assert_eq!(dropped, 1);
        assert_eq!(e.chunks(), 1);
        assert_eq!(e.len(), 1);
        assert_eq!(e.get(0, 5, 10, 4), Some(7));
        assert!(e.record(0, 1, 1, 1, 9));
        assert_eq!(e.get(0, 1, 1, 1), Some(9));
        assert_eq!(e.get(0, 5, 10, 4), Some(7));
    }
}
