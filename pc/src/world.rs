//! PC chunk storage with the same generator and edit replay semantics as the
//! PS1 streaming world. Chunks are generated on demand around the player and
//! player edits are stored in the shared `edits::Edits` store (and replayed
//! whenever a chunk is (re)generated).

use crate::edits::Edits;
pub use crate::terrain::CH;
use crate::terrain::{self, CHUNK_VOL, CW, CWU};
use crate::{
    bstate, blocks, floor_div, kind_of, shape, world_to_block_x, world_to_block_y,
    world_to_block_z, AIR, BLOCK, PLAYER_HALF_W, PLAYER_HEIGHT,
};
use std::collections::HashMap;

pub struct World {
    pub seed: i32,
    pub dim: u8,
    pub chunks: HashMap<(u8, i32, i32), Box<[u8; CHUNK_VOL]>>,
}

impl World {
    pub fn new(seed: i32, dim: u8) -> Self {
        Self {
            seed,
            dim,
            chunks: HashMap::new(),
        }
    }

    pub fn clear(&mut self, seed: i32, dim: u8) {
        self.seed = seed;
        self.dim = dim;
        self.chunks.clear();
    }

    pub fn key(dim: u8, x: i32, z: i32) -> (u8, i32, i32) {
        (dim, floor_div(x, CW), floor_div(z, CW))
    }

    pub fn chunk_loaded(&self, dim: u8, cx: i32, cz: i32) -> bool {
        self.chunks.contains_key(&(dim, cx, cz))
    }

    pub fn column_loaded(&self, x: i32, z: i32) -> bool {
        let k = Self::key(self.dim, x, z);
        self.chunks.contains_key(&k)
    }

    /// Generate one chunk if missing, then replay the edit store onto it.
    pub fn ensure_chunk(&mut self, cx: i32, cz: i32, edits: &Edits) {
        let k = (self.dim, cx, cz);
        if self.chunks.contains_key(&k) {
            return;
        }
        let dim = self.dim;
        let seed = self.seed;
        // Sugar cane checks neighbouring loaded columns at generation time,
        // exactly as the PS1 generator's world::get does (the chunk being
        // generated is not published yet, so only earlier neighbours answer).
        let chunks = &self.chunks;
        let mut get = |x: i32, y: i32, z: i32| -> u8 {
            if y < 0 || y >= CH {
                return AIR;
            }
            let nk = (dim, floor_div(x, CW), floor_div(z, CW));
            let Some(blk) = chunks.get(&nk) else {
                return AIR;
            };
            let lx = (x - nk.1 * CW) as usize;
            let lz = (z - nk.2 * CW) as usize;
            blk[terrain::lidx(lx, y as usize, lz)]
        };
        let mut blk = terrain::gen_chunk(seed, dim, cx, cz, &mut get);
        edits.for_chunk(dim, cx, cz, |lx, ly, lz, b| {
            if lx < CWU && ly < CH as usize && lz < CWU {
                blk[terrain::lidx(lx, ly, lz)] = bstate::migrate(b);
            }
        });
        self.chunks.insert(k, blk);
    }

    /// Ensure all chunks in a square ring around block column (bx, bz).
    pub fn ensure_around(&mut self, bx: i32, bz: i32, edits: &Edits, radius: i32) {
        let pcx = floor_div(bx, CW);
        let pcz = floor_div(bz, CW);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                self.ensure_chunk(pcx + dx, pcz + dz, edits);
            }
        }
    }

    /// Same as ensure_around but in the PS1 sync_init order (row by row) for
    /// matching decoration edge cases on a freshly generated ring.
    pub fn ensure_ring_order(&mut self, bx: i32, bz: i32, edits: &Edits, radius: i32) {
        let pcx = floor_div(bx, CW);
        let pcz = floor_div(bz, CW);
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                self.ensure_chunk(pcx + dx, pcz + dz, edits);
            }
        }
    }

    pub fn get(&self, dim: u8, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 || y >= CH {
            return AIR;
        }
        let cx = floor_div(x, CW);
        let cz = floor_div(z, CW);
        let Some(blk) = self.chunks.get(&(dim, cx, cz)) else {
            return AIR;
        };
        let lx = (x - cx * CW) as usize;
        let lz = (z - cz * CW) as usize;
        blk[terrain::lidx(lx, y as usize, lz)]
    }

    pub fn get_cur(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get(self.dim, x, y, z)
    }

    /// Direct write into a loaded chunk (edits are recorded separately).
    pub fn set(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) {
        if y < 0 || y >= CH {
            return;
        }
        let cx = floor_div(x, CW);
        let cz = floor_div(z, CW);
        if let Some(blk) = self.chunks.get_mut(&(dim, cx, cz)) {
            let lx = (x - cx * CW) as usize;
            let lz = (z - cz * CW) as usize;
            blk[terrain::lidx(lx, y as usize, lz)] = b;
        }
    }

    /// Break a block and drop its item (if the player can harvest it).
    pub fn surface_y(&self, dim: u8, x: i32, z: i32) -> i32 {
        if dim == 1 {
            let mut y = 1;
            while y < CH - 2 {
                if self.get(dim, x, y, z) == AIR
                    && self.get(dim, x, y + 1, z) == AIR
                    && self.get(dim, x, y - 1, z) != AIR
                {
                    return y;
                }
                y += 1;
            }
            return 1;
        }
        if dim == 2 {
            // Void island deck.
            for y in (1..CH - 1).rev() {
                let b = self.get(dim, x, y, z);
                if b != AIR && !crate::is_water(b) {
                    return y + 1;
                }
            }
            return 1;
        }
        if !self.column_loaded(x, z) {
            return terrain::height_at(self.seed, x, z) + 1;
        }
        let mut y = CH - 1;
        while y > 0 {
            let b = self.get(dim, x, y, z);
            if b != AIR && !crate::is_water(b) && b != crate::LEAVES && b != crate::WOOD {
                return y + 1;
            }
            y -= 1;
        }
        1
    }

    /// Does the player's body box at (cx, feet, cz) overlap a solid block?
    pub fn aabb_collides(&self, cx: i32, feet: i32, cz: i32) -> bool {
        self.aabb_collides_dims(cx, feet, cz, PLAYER_HALF_W, PLAYER_HEIGHT)
    }

    pub fn aabb_collides_dims(
        &self,
        cx: i32,
        feet: i32,
        cz: i32,
        halfw: i32,
        height: i32,
    ) -> bool {
        let bx0 = world_to_block_x(cx - halfw);
        let bx1 = world_to_block_x(cx + halfw);
        let by0 = world_to_block_y(feet);
        let by1 = world_to_block_y(feet + height);
        let bz0 = world_to_block_z(cz - halfw);
        let bz1 = world_to_block_z(cz + halfw);
        for bx in bx0..=bx1 {
            // One extra layer below: fences keep a 1.5-block (here 2-block)
            // collision column so no entity can hop over them.
            for by in (by0 - 1)..=by1 {
                for bz in bz0..=bz1 {
                    let b = self.get(self.dim, bx, by, bz);
                    if b == AIR {
                        continue;
                    }
                    if kind_of(b) == crate::FENCE {
                        let top = (by + 2) * BLOCK;
                        if feet < top && feet + height > by * BLOCK {
                            return true;
                        }
                    } else if by >= by0 {
                        match shape::solid(b) {
                            shape::Solid::No => {}
                            shape::Solid::Parts => {
                                if shape::body_hits(b, bx, by, bz, cx, feet, cz, halfw, height) {
                                    return true;
                                }
                            }
                            shape::Solid::Full => {
                                if !crate::is_water(b)
                                    && !crate::is_lava(b)
                                    && !blocks::is_cross_plant(b)
                                {
                                    return true;
                                }
                            }
                        }
                    }
                }
            }
        }
        false
    }

    pub fn in_water_body(&self, cx: i32, feet: i32, cz: i32) -> bool {
        let bx = world_to_block_x(cx);
        let bz = world_to_block_z(cz);
        crate::is_water(self.get(self.dim, bx, world_to_block_y(feet + 8), bz))
            || crate::is_water(self.get(
                self.dim,
                bx,
                world_to_block_y(feet + PLAYER_HEIGHT / 2),
                bz,
            ))
    }

    pub fn at_ladder(&self, cx: i32, feet: i32, cz: i32) -> bool {
        let bx = world_to_block_x(cx);
        let bz = world_to_block_z(cz);
        kind_of(self.get(self.dim, bx, world_to_block_y(feet + 8), bz)) == crate::LADDER
    }

    pub fn supported(&self, cx: i32, feet: i32, cz: i32) -> bool {
        self.aabb_collides_dims(cx, feet - 2, cz, PLAYER_HALF_W, PLAYER_HEIGHT)
    }

    /// Can a grounded body at (cx, feet, cz) step up onto a half-block
    /// (slab or stair level)? Needs headroom at the raised height and a solid
    /// surface just below the new feet.
    pub fn can_step_up(&self, cx: i32, feet: i32, cz: i32) -> bool {
        let ny = feet + BLOCK / 2;
        !self.aabb_collides(cx, ny, cz) && self.supported(cx, ny, cz)
    }

    /// Voxel raycast from the eye along a look vector (in Q12 sin/cos angles),
    /// up to `reach` world units. Returns the hit block cell, the face normal
    /// (pointing back toward the player) and the adjacent placement cell.
    pub fn raycast(
        &self,
        ox: i32,
        oy: i32,
        oz: i32,
        dx: f32,
        dy: f32,
        dz: f32,
        reach: f32,
    ) -> Option<Pick> {
        let x = ox as f32;
        let y = oy as f32;
        let z = oz as f32;
        let mut bx = floor_div(ox, BLOCK);
        let mut by = floor_div(oy, BLOCK);
        let mut bz = floor_div(oz, BLOCK);
        let stepx = if dx > 0.0 { 1 } else if dx < 0.0 { -1 } else { 0 };
        let stepy = if dy > 0.0 { 1 } else if dy < 0.0 { -1 } else { 0 };
        let stepz = if dz > 0.0 { 1 } else if dz < 0.0 { -1 } else { 0 };
        let t_dx = if dx != 0.0 {
            (BLOCK as f32 / dx.abs()).abs()
        } else {
            f32::INFINITY
        };
        let t_dy = if dy != 0.0 {
            (BLOCK as f32 / dy.abs()).abs()
        } else {
            f32::INFINITY
        };
        let t_dz = if dz != 0.0 {
            (BLOCK as f32 / dz.abs()).abs()
        } else {
            f32::INFINITY
        };
        let next_x = if stepx > 0 {
            (bx + 1) * BLOCK
        } else {
            bx * BLOCK
        };
        let next_y = if stepy > 0 {
            (by + 1) * BLOCK
        } else {
            by * BLOCK
        };
        let next_z = if stepz > 0 {
            (bz + 1) * BLOCK
        } else {
            bz * BLOCK
        };
        let mut t_max_x = if stepx != 0 {
            ((next_x as f32 - x) / dx).abs()
        } else {
            f32::INFINITY
        };
        let mut t_max_y = if stepy != 0 {
            ((next_y as f32 - y) / dy).abs()
        } else {
            f32::INFINITY
        };
        let mut t_max_z = if stepz != 0 {
            ((next_z as f32 - z) / dz).abs()
        } else {
            f32::INFINITY
        };
        let mut nx = 0i32;
        let mut ny = 0i32;
        let mut nz = 0i32;
        for _ in 0..128 {
            let b = self.get(self.dim, bx, by, bz);
            if b != AIR
                && !crate::is_water(b)
                && !crate::is_lava(b)
                && !matches!(kind_of(b), crate::WIRE)
            {
                return Some(Pick {
                    hit: true,
                    bx,
                    by,
                    bz,
                    px: bx + nx,
                    py: by + ny,
                    pz: bz + nz,
                    nx,
                    ny,
                    nz,
                });
            }
            if t_max_x < t_max_y && t_max_x < t_max_z {
                let t = t_max_x;
                if t > reach {
                    break;
                }
                bx += stepx;
                nx = -stepx;
                ny = 0;
                nz = 0;
                t_max_x += t_dx;
            } else if t_max_y < t_max_z {
                let t = t_max_y;
                if t > reach {
                    break;
                }
                by += stepy;
                nx = 0;
                ny = -stepy;
                nz = 0;
                t_max_y += t_dy;
            } else {
                let t = t_max_z;
                if t > reach {
                    break;
                }
                bz += stepz;
                nx = 0;
                ny = 0;
                nz = -stepz;
                t_max_z += t_dz;
            }
        }
        None
    }
}

#[derive(Copy, Clone, Debug)]
pub struct Pick {
    pub hit: bool,
    pub bx: i32,
    pub by: i32,
    pub bz: i32,
    pub px: i32,
    pub py: i32,
    pub pz: i32,
    pub nx: i32,
    pub ny: i32,
    pub nz: i32,
}

impl Pick {
    pub const NONE: Pick = Pick {
        hit: false,
        bx: 0,
        by: 0,
        bz: 0,
        px: 0,
        py: 0,
        pz: 0,
        nx: 0,
        ny: 0,
        nz: 0,
    };
}


// ---------------------------------------------------------------------------
// PS1-shared API shims (`crate::world::...` in shared modules)
// ---------------------------------------------------------------------------

pub const DIM_OVERWORLD: u8 = 0;
pub const DIM_INFERNO: u8 = 1;
pub const DIM_VOID: u8 = 2;

pub const PRECIP_NONE: u8 = 0;
pub const PRECIP_RAIN: u8 = 1;
pub const PRECIP_SNOW: u8 = 2;

/// Current-dimension block read for shared modules.
pub fn get(x: i32, y: i32, z: i32) -> u8 {
    crate::shim::with_world(|w| w.get(w.dim, x, y, z))
}

/// Current-dimension block write without recording an edit.
pub fn set(x: i32, y: i32, z: i32, b: u8) {
    crate::shim::with_world(|w| w.set(w.dim, x, y, z, b));
}

pub fn dimension() -> u8 {
    crate::shim::with_world(|w| w.dim)
}

pub fn column_loaded(x: i32, z: i32) -> bool {
    crate::shim::with_world(|w| {
        let key = World::key(w.dim, x, z);
        w.chunks.contains_key(&key)
    })
}

pub fn surface_y(x: i32, z: i32) -> i32 {
    crate::shim::with_world(|w| w.surface_y(w.dim, x, z))
}

/// Queue a blast for the host simulation to apply (blocks break after the
/// caller's entity effects, like the PS1 job queue).
pub fn explode(x: i32, y: i32, z: i32, power: i32, seed: u32) -> bool {
    if power <= 0 || power > crate::blast::MAX_POWER {
        return false;
    }
    crate::shim::request_explosion(x, y, z, power, seed)
}

pub fn fire_live() -> bool {
    crate::shim::fire_live()
}

pub fn set_raining(on: bool) {
    crate::shim::set_raining(on);
}

pub fn precipitation(wx: i32, wz: i32) -> u8 {
    if dimension() != DIM_OVERWORLD {
        return PRECIP_NONE;
    }
    if crate::mode::flat() || crate::mode::sky() {
        return PRECIP_RAIN;
    }
    let seed = crate::shim::with_world(|w| w.seed);
    let h = terrain::height_at(seed, wx, wz);
    let b = terrain::biome_at(seed, wx, wz, h);
    if b == terrain::B_DESERT {
        PRECIP_NONE
    } else if b == terrain::B_SNOW || h > 50 || b == terrain::B_OCEAN {
        // Cold ocean becomes snowy in the generator's biome map; use that
        // simplified split for the host weather effect.
        if b == terrain::B_SNOW || h > 50 {
            PRECIP_SNOW
        } else {
            PRECIP_RAIN
        }
    } else {
        PRECIP_RAIN
    }
}

pub fn is_cross_plant(b: u8) -> bool {
    crate::blocks::is_cross_plant(b)
}
