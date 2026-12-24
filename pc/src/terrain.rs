//! Terrain generator, ported 1:1 from game/src/world.rs so a seed and the set
//! of block edits produce the same world on PC and PlayStation 1.
//!
//! Chunks are 16x16x64, indexed `lidx(lx, ly, lz) = (ly * 16 + lz) * 16 + lx`.
//! Only pure generation lives here; chunk streaming and edits belong to world.rs.

use crate::{
    floor_div, AIR, CACTUS, CLAY, COAL_ORE, DIAMOND_ORE, DIRT, EMBER_CAP, GOLD_ORE, GRASS, IRON_ORE,
    LAVA, LEAVES, LUMISTONE, OBSIDIAN, SAND, SINK_SAND, SNOW, STONE, SUGAR_CANE, TALL_GRASS,
    VOID_STONE, WATER, WOOD, CINDERSTONE, FLOWER_R, FLOWER_Y,
};
use psx_math::int32::isqrt_i32;

pub const CW: i32 = 16;
pub const CH: i32 = 64;
pub const CWU: usize = 16;
pub const CHU: usize = 64;
pub const CHUNK_VOL: usize = CWU * CWU * CHU;
pub const CHUNK_AREA: usize = CWU * CWU;

const SEA: i32 = 28;
const LAVA_Y: i32 = 9;
const CAVE_TOP: i32 = 40;
pub const SEED: i32 = 0x5D2C;

#[inline]
pub fn lidx(lx: usize, ly: usize, lz: usize) -> usize {
    (ly * CWU + lz) * CWU + lx
}

#[inline]
fn hash2(x: i32, z: i32, seed: i32) -> i32 {
    let mut h = (x
        .wrapping_mul(73856093)
        .wrapping_add(z.wrapping_mul(19349663))
        .wrapping_add(seed.wrapping_mul(83492791))) as u32;
    h ^= h >> 13;
    h = h.wrapping_mul(1274126177);
    h ^= h >> 16;
    (h & 0xFF) as i32
}

#[inline]
fn smooth(t: i32) -> i32 {
    (t * t * (768 - 2 * t)) / 65536
}

fn vnoise<const S: i32>(x: i32, z: i32, seed: i32) -> i32 {
    let gx = floor_div(x, S);
    let gz = floor_div(z, S);
    let fx = smooth((x - gx * S) * 256 / S);
    let fz = smooth((z - gz * S) * 256 / S);
    let h00 = hash2(gx, gz, seed);
    let h10 = hash2(gx + 1, gz, seed);
    let h01 = hash2(gx, gz + 1, seed);
    let h11 = hash2(gx + 1, gz + 1, seed);
    let a = h00 + (h10 - h00) * fx / 256;
    let b = h01 + (h11 - h01) * fx / 256;
    a + (b - a) * fz / 256
}

pub const B_OCEAN: u8 = 0;
pub const B_PLAINS: u8 = 1;
pub const B_DESERT: u8 = 2;
pub const B_MOUNTAIN: u8 = 3;
pub const B_SNOW: u8 = 4;

const CONT_SPLINE: [(i32, i32); 7] = [
    (0, 8),
    (42, 15),
    (72, 23),
    (92, 32),
    (128, 38),
    (190, 43),
    (255, 50),
];

fn spline(x: i32, pts: &[(i32, i32)]) -> i32 {
    if x <= pts[0].0 {
        return pts[0].1;
    }
    let mut i = 0;
    while i + 1 < pts.len() {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[i + 1];
        if x <= x1 {
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
        }
        i += 1;
    }
    pts[pts.len() - 1].1
}

fn shape_from(cont: i32, ero: i32, hill: i32, mtn: i32) -> i32 {
    let base = spline(cont, &CONT_SPLINE);
    let e = ero * ero / 255;
    let mut amp = 2 + e * 18 / 255;
    if base < SEA {
        amp /= 3;
    }
    let mut h = base + (hill - 128) * amp / 64;
    if mtn > 180 && base >= SEA {
        let m = mtn - 180;
        h += m * m / 95;
    }
    h.clamp(2, CH - 4)
}

#[inline]
pub fn seedx(seed_extra: i32) -> i32 {
    SEED ^ seed_extra
}

/// Sky Islands world type: `(surface y, bottom y)` for a floating island, or
/// None for open sky. Mirrors game/src/world.rs::sky_column exactly.
const SKY_SALT: i32 = 0x3D42;

fn sky_column(seed_extra: i32, wx: i32, wz: i32) -> Option<(i32, i32)> {
    let s = seedx(seed_extra) + SKY_SALT;
    let cont = vnoise::<96>(wx, wz, s);
    let edge = vnoise::<24>(wx, wz, s + 17);
    let gap = vnoise::<96>(wx, wz, s + 71);
    let shape = cont + (edge - 128) / 2 + (gap - 128) / 4;
    if shape < 140 {
        return None;
    }
    let depth = (shape - 140) / 4;
    let alt = vnoise::<192>(wx, wz, s + 37);
    let top = (24 + alt * 24 / 255 + (edge - 128) / 24).clamp(18, 56);
    let thick = 3 + depth.min(8);
    let bottom = (top - thick).max(2);
    Some((top, bottom))
}

pub fn height_at(seed_extra: i32, wx: i32, wz: i32) -> i32 {
    if crate::mode::flat() {
        return 3;
    }
    if crate::mode::sky() {
        return match sky_column(seed_extra, wx, wz) {
            Some((top, _)) => top,
            None => 1,
        };
    }
    let s = seedx(seed_extra);
    shape_from(
        vnoise::<192>(wx, wz, s),
        vnoise::<112>(wx, wz, s + 31),
        vnoise::<44>(wx, wz, s + 11),
        vnoise::<170>(wx, wz, s + 23),
    )
}

fn biome_from(temp: i32, h: i32) -> u8 {
    if h < SEA - 2 {
        return B_OCEAN;
    }
    if h > SEA + 16 {
        B_MOUNTAIN
    } else if temp < 74 {
        B_SNOW
    } else if temp > 190 {
        B_DESERT
    } else {
        B_PLAINS
    }
}

pub fn biome_at(seed_extra: i32, wx: i32, wz: i32, h: i32) -> u8 {
    if crate::mode::flat() {
        return B_PLAINS;
    }
    if crate::mode::sky() {
        return if sky_column(seed_extra, wx, wz).is_some() {
            B_PLAINS
        } else {
            B_MOUNTAIN
        };
    }
    biome_from(vnoise::<96>(wx, wz, seedx(seed_extra) + 50), h)
}

/// PS1 world::pick_spawn (same search rings, same open-plains predicate).
pub fn pick_spawn(seed_extra: i32, bx: i32, bz: i32) -> (i32, i32) {
    if crate::mode::flat() {
        return (bx, bz);
    }
    if crate::mode::sky() {
        fn good(seed_extra: i32, wx: i32, wz: i32) -> bool {
            let Some((top, _)) = sky_column(seed_extra, wx, wz) else {
                return false;
            };
            if !(30..=40).contains(&top) {
                return false;
            }
            if vnoise::<24>(wx, wz, seedx(seed_extra) + 200) > 150 {
                return false;
            }
            let mut n = 0;
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if let Some((t, _)) = sky_column(seed_extra, wx + dx, wz + dz) {
                        if (t - top).abs() <= 2 {
                            n += 1;
                        }
                    }
                }
            }
            n >= 8
        }
        let mut r: i32 = 0;
        while r <= 512 {
            let step = if r > 64 { 8 } else { 4 };
            let mut dz: i32 = -r;
            while dz <= r {
                let mut dx: i32 = -r;
                while dx <= r {
                    if dx.abs().max(dz.abs()) == r && good(seed_extra, bx + dx, bz + dz) {
                        return (bx + dx, bz + dz);
                    }
                    dx += step;
                }
                dz += step;
            }
            r += step;
        }
        return (bx, bz);
    }
    fn open_plains(seed_extra: i32, wx: i32, wz: i32) -> bool {
        let h = height_at(seed_extra, wx, wz);
        if !(SEA + 2..=SEA + 14).contains(&h)
            || biome_at(seed_extra, wx, wz, h) != B_PLAINS
        {
            return false;
        }
        if vnoise::<24>(wx, wz, seedx(seed_extra) + 200) > 150 {
            return false;
        }
        true
    }
    fn relief(seed_extra: i32, wx: i32, wz: i32) -> i32 {
        let h = height_at(seed_extra, wx, wz);
        let (mut lo, mut hi) = (h, h);
        for (dx, dz) in [(8, 0), (-8, 0), (0, 8), (0, -8)] {
            let n = height_at(seed_extra, wx + dx, wz + dz);
            lo = lo.min(n);
            hi = hi.max(n);
        }
        hi - lo
    }
    const RING: [(i32, i32); 9] = [
        (0, 0),
        (24, 0),
        (-24, 0),
        (0, 24),
        (0, -24),
        (17, 17),
        (-17, 17),
        (17, -17),
        (-17, -17),
    ];
    let mut r: i32 = 0;
    while r <= 256 {
        let step = if r > 64 { 8 } else { 4 };
        let mut dz: i32 = -r;
        while dz <= r {
            let mut dx: i32 = -r;
            while dx <= r {
                if dx.abs().max(dz.abs()) == r {
                    let (cx, cz) = (bx + dx, bz + dz);
                    if open_plains(seed_extra, cx, cz) {
                        let mut n = 0;
                        for (rx, rz) in RING {
                            if open_plains(seed_extra, cx + rx, cz + rz) {
                                n += 1;
                            }
                        }
                        if n >= 8 && relief(seed_extra, cx, cz) <= 3 {
                            return (cx, cz);
                        }
                    }
                }
                dx += step;
            }
            dz += step;
        }
        r += step;
    }
    (bx, bz)
}

const ORE_VEINS: [(u8, i32, i32, i32); 4] = [
    (COAL_ORE, 18, 58, 9),
    (IRON_ORE, 8, 46, 7),
    (GOLD_ORE, 5, 26, 5),
    (DIAMOND_ORE, 3, 13, 4),
];

/// Sky islands are thin floating slabs around y=18..56 with stone only a few
/// layers thick, so seed veins relative to the island top instead.
const SKY_ORE_VEINS: [(u8, i32, i32, i32); 4] = [
    (COAL_ORE, 12, 8, 9),
    (IRON_ORE, 6, 8, 7),
    (GOLD_ORE, 3, 8, 5),
    (DIAMOND_ORE, 2, 8, 4),
];

fn scatter_ores(
    blk: &mut [u8; CHUNK_VOL],
    seed_extra: i32,
    cx: i32,
    cz: i32,
    heights: &[i32; CHUNK_AREA],
) {
    let sx = seedx(seed_extra);
    let sky = crate::mode::sky();
    let veins = if sky { &SKY_ORE_VEINS } else { &ORE_VEINS };
    for (t, &(kind, tries, span, walk)) in veins.iter().enumerate() {
        for i in 0..tries {
            let salt = sx + 91 + t as i32 * 17 + i * 131;
            let a = hash2(cx, cz, salt);
            let b = hash2(cx + 31, cz - 17, salt);
            let c = hash2(cx - 13, cz + 41, salt);
            let mut lx = (a as usize) & 15;
            let mut lz = (b as usize) & 15;
            let mut ly = (c * c / 255 * (span - 2) / 255 + 1) as usize;
            if sky {
                // Most of a sky chunk is open air; step to a land column.
                let mut n = 0;
                while n < 4 && heights[lz * CWU + lx] == 0 {
                    lx = (lx + 1) & 15;
                    lz = (lz + 3) & 15;
                    n += 1;
                }
                let top = heights[lz * CWU + lx];
                if top == 0 {
                    continue;
                }
                ly = (top - 3 - c * span / 255).max(1) as usize;
            }
            for step in 0..walk {
                if ly < CHU && blk[lidx(lx, ly, lz)] == STONE {
                    blk[lidx(lx, ly, lz)] = kind;
                }
                let d = hash2(step + i * 7, t as i32, salt);
                match d & 7 {
                    0 => lx = (lx + 1) & 15,
                    1 => lx = (lx + 15) & 15,
                    2 => lz = (lz + 1) & 15,
                    3 => lz = (lz + 15) & 15,
                    4 => ly = if ly + 1 < CHU { ly + 1 } else { ly },
                    5 => ly = if ly > 1 { ly - 1 } else { ly },
                    6 => lx = (lx + 1) & 15,
                    _ => lz = (lz + 1) & 15,
                }
            }
        }
    }
}

fn cave_density(seed_extra: i32, x: i32, y: i32, z: i32) -> i32 {
    let xx = x + y * 7;
    let zz = z - y * 5 + x;
    vnoise::<13>(xx, zz, seedx(seed_extra) + 77)
}

fn gen_column(
    blk: &mut [u8; CHUNK_VOL],
    seed_extra: i32,
    lx: usize,
    lz: usize,
    wx: i32,
    wz: i32,
    h: i32,
    bm: u8,
) {
    let sub = if bm == B_DESERT || bm == B_OCEAN {
        SAND
    } else {
        DIRT
    };
    let top = match bm {
        B_DESERT | B_OCEAN => SAND,
        B_SNOW => SNOW,
        B_MOUNTAIN if h > SEA + 22 => SNOW,
        _ => GRASS,
    };
    let base = lidx(lx, 0, lz);
    const STRIDE: usize = CWU * CWU;
    let mut put_run = |y0: i32, y1: i32, b: u8| {
        let lo = y0.max(0);
        let hi = y1.min(CH);
        let mut y = lo;
        let mut i = base + lo as usize * STRIDE;
        while y < hi {
            blk[i] = b;
            i += STRIDE;
            y += 1;
        }
    };
    put_run(0, 1, STONE);
    put_run(1, h - 4, STONE);
    put_run((h - 4).max(1), h, sub);
    put_run(h, h + 1, top);
    put_run(h + 1, SEA + 1, WATER);

    let hi = (h - 3).min(CAVE_TOP + 1);
    let mut y = 3;
    let mut cave_air = false;
    let mut i = base + 3 * STRIDE;
    while y < hi {
        if y & 3 == 0 {
            let d = cave_density(seed_extra, wx, y, wz);
            cave_air = d > 196 && d < 208;
        }
        if cave_air {
            blk[i] = if y < LAVA_Y { LAVA } else { AIR };
        }
        i += STRIDE;
        y += 1;
    }
}

fn maybe_tree(
    blk: &mut [u8; CHUNK_VOL],
    seed_extra: i32,
    lx: usize,
    lz: usize,
    wx: i32,
    wz: i32,
    h: i32,
    bm: u8,
) {
    let sx = seedx(seed_extra);
    if lx < 2 || lx > 13 || lz < 2 || lz > 13 {
        return;
    }
    if bm == B_DESERT {
        if blk[lidx(lx, h as usize, lz)] == SAND
            && hash2(wx, wz, sx + 400) % 97 == 0
            && (h + 3) < CH as i32
        {
            let tall = 1 + (hash2(wx, wz, sx + 401) % 3) as i32;
            for t in 1..=tall {
                blk[lidx(lx, (h + t) as usize, lz)] = CACTUS;
            }
        }
        return;
    }
    if h < SEA - 1 && h >= SEA - 4 && hash2(wx, wz, sx + 402) % 11 == 0 {
        if blk[lidx(lx, h as usize, lz)] == SAND || blk[lidx(lx, h as usize, lz)] == DIRT {
            blk[lidx(lx, h as usize, lz)] = CLAY;
        }
        return;
    }
    if bm != B_PLAINS && bm != B_MOUNTAIN {
        return;
    }
    if blk[lidx(lx, h as usize, lz)] != GRASS {
        return;
    }
    let dens = vnoise::<24>(wx, wz, sx + 200);
    let gate = if dens > 168 { 13 } else { 48 };
    if hash2(wx, wz, sx + 300) % gate != 0 {
        return;
    }
    let base = h + 1;
    if base + 6 >= CH {
        return;
    }
    for t in 0..4 {
        blk[lidx(lx, (base + t) as usize, lz)] = WOOD;
    }
    let mut dz = -2i32;
    while dz <= 2 {
        let mut dx = -2i32;
        while dx <= 2 {
            let dist = dx * dx + dz * dz;
            let y0 = base + 3;
            let y1 = base + if dist <= 2 { 5 } else { 4 };
            let mut ly = y0;
            while ly <= y1 {
                if dist <= 4 && !(dx == 0 && dz == 0 && ly < base + 5) {
                    let cx = (lx as i32 + dx) as usize;
                    let cz = (lz as i32 + dz) as usize;
                    blk[lidx(cx, ly as usize, cz)] = LEAVES;
                }
                ly += 1;
            }
            dx += 1;
        }
        dz += 1;
    }
}

fn maybe_decoration(
    blk: &mut [u8; CHUNK_VOL],
    seed_extra: i32,
    lx: usize,
    lz: usize,
    wx: i32,
    wz: i32,
    h: i32,
) {
    if h < 0 || h + 1 >= CH as i32 {
        return;
    }
    if blk[lidx(lx, h as usize, lz)] != GRASS {
        return;
    }
    let top = (h + 1) as usize;
    if blk[lidx(lx, top, lz)] != AIR {
        return;
    }
    // Keep meadows light to match PS1: clearing ground breaks the foliage too,
    // and every popped plant is an AIR edit in the save. About one column in
    // eight (9% tall grass, 2% red flowers, 1% yellow).
    let plant = match hash2(wx, wz, seedx(seed_extra) + 500) % 100 {
        0..=8 => TALL_GRASS,
        9..=10 => FLOWER_R,
        11 => FLOWER_Y,
        _ => return,
    };
    blk[lidx(lx, top, lz)] = plant;
}

fn place_cane(
    blk: &mut [u8; CHUNK_VOL],
    _seed_extra: i32,
    lx: usize,
    lz: usize,
    wx: i32,
    wz: i32,
    h: i32,
    get: &mut dyn FnMut(i32, i32, i32) -> u8,
) {
    if h < 1 || h + 3 >= CH {
        return;
    }
    let base = lidx(lx, 0, lz);
    const STRIDE: usize = CWU * CWU;
    if blk[base + h as usize * STRIDE] != SAND {
        return;
    }
    let wet = crate::is_water(get(wx + 1, h, wz))
        || crate::is_water(get(wx - 1, h, wz))
        || crate::is_water(get(wx, h, wz + 1))
        || crate::is_water(get(wx, h, wz - 1));
    if !wet || (hash2(wx, wz, 0x5CA9) & 7) != 0 {
        return;
    }
    let tall = 1 + (hash2(wx, wz, 0x11E) & 3).min(2);
    for k in 0..tall {
        blk[base + (h + 1 + k) as usize * STRIDE] = SUGAR_CANE;
    }
}

fn gen_flat_column(blk: &mut [u8; CHUNK_VOL], lx: usize, lz: usize) {
    const STRIDE: usize = CWU * CWU;
    let base = lidx(lx, 0, lz);
    blk[base] = STONE;
    blk[base + STRIDE] = DIRT;
    blk[base + 2 * STRIDE] = DIRT;
    blk[base + 3 * STRIDE] = GRASS;
}

fn gen_nether_column(blk: &mut [u8; CHUNK_VOL], lx: usize, lz: usize, wx: i32, wz: i32) {
    const LAVA_SEA: i32 = 10;
    const ROOF: i32 = CH - 6;
    let f = (hash2(wx >> 2, wz >> 2, 0x5EA) & 7) + (hash2(wx >> 4, wz >> 4, 0x11) & 7);
    let floor = 6 + f;
    let c = hash2(wx >> 3, wz >> 3, 0xC0FF) & 5;
    let roof = ROOF - c;
    let base = lidx(lx, 0, lz);
    const STRIDE: usize = CWU * CWU;
    let mut put_run = |y0: i32, y1: i32, b: u8| {
        let lo = y0.max(0);
        let hi = y1.min(CH);
        let mut y = lo;
        let mut i = base + lo as usize * STRIDE;
        while y < hi {
            blk[i] = b;
            i += STRIDE;
            y += 1;
        }
    };
    put_run(0, 1, STONE);
    put_run(1, floor, CINDERSTONE);
    if floor <= LAVA_SEA {
        put_run(floor, LAVA_SEA + 1, LAVA);
        put_run(LAVA_SEA + 1, roof, AIR);
    } else {
        put_run(floor, roof, AIR);
    }
    put_run(roof, CH - 1, CINDERSTONE);
    put_run(CH - 1, CH, STONE);
    if floor > LAVA_SEA && (hash2(wx, wz, 0x503) & 15) < 3 {
        blk[base + (floor as usize - 1) * STRIDE] = SINK_SAND;
        if (hash2(wx, wz, 0x7A27) & 7) < 2 {
            blk[base + floor as usize * STRIDE] = EMBER_CAP;
        }
    }
    if (hash2(wx, wz, 0x61A) & 31) < 2 {
        blk[base + roof as usize * STRIDE] = LUMISTONE;
    }
}

fn gen_end_column(blk: &mut [u8; CHUNK_VOL], lx: usize, lz: usize, wx: i32, wz: i32) {
    const ISLAND_R: i32 = 44;
    const DECK: i32 = 32;
    let d2 = wx * wx + wz * wz;
    let base = lidx(lx, 0, lz);
    const STRIDE: usize = CWU * CWU;
    let mut put_run = |y0: i32, y1: i32, b: u8| {
        let lo = y0.max(0);
        let hi = y1.min(CH);
        let mut y = lo;
        let mut i = base + lo as usize * STRIDE;
        while y < hi {
            blk[i] = b;
            i += STRIDE;
            y += 1;
        }
    };
    if d2 > ISLAND_R * ISLAND_R {
        put_run(0, CH, AIR);
        return;
    }
    let r = isqrt_i32(d2);
    let thick = 4 + (ISLAND_R - r) / 4;
    put_run(0, DECK - thick, AIR);
    put_run(DECK - thick, DECK + 1, VOID_STONE);
    put_run(DECK + 1, CH, AIR);
    if r > ISLAND_R / 2 && r < ISLAND_R - 6 {
        let a = (hash2(wx / 6, wz / 6, 0xE4D) & 15) as i32;
        if a == 0 {
            let top = DECK + 6 + (hash2(wx / 6, wz / 6, 0x91) & 7);
            put_run(DECK + 1, top, OBSIDIAN);
        }
    }
}

/// Generate one full chunk exactly as the PS1 generator does.
/// `get` answers for already-loaded neighbouring chunks (used only by sugar
/// cane placement, as in the PS1 streaming generator).
pub fn gen_chunk(
    seed_extra: i32,
    dim: u8,
    cx: i32,
    cz: i32,
    get: &mut dyn FnMut(i32, i32, i32) -> u8,
) -> Box<[u8; CHUNK_VOL]> {
    let mut blk = Box::new([AIR; CHUNK_VOL]);
    if dim == 2 {
        for col in 0..CHUNK_AREA {
            let lx = col % CWU;
            let lz = col / CWU;
            gen_end_column(&mut blk, lx, lz, cx * CW + lx as i32, cz * CW + lz as i32);
        }
        return blk;
    }
    if dim == 1 {
        for col in 0..CHUNK_AREA {
            let lx = col % CWU;
            let lz = col / CWU;
            gen_nether_column(&mut blk, lx, lz, cx * CW + lx as i32, cz * CW + lz as i32);
        }
        return blk;
    }
    let mut heights = [0i32; CHUNK_AREA];
    let mut biomes = [0u8; CHUNK_AREA];
    if crate::mode::flat() {
        for col in 0..CHUNK_AREA {
            let lx = col % CWU;
            let lz = col / CWU;
            gen_flat_column(&mut blk, lx, lz);
        }
        return blk;
    }
    if crate::mode::sky() {
        let mut heights = [0i32; CHUNK_AREA];
        let mut biomes = [0u8; CHUNK_AREA];
        for col in 0..CHUNK_AREA {
            let lx = col % CWU;
            let lz = col / CWU;
            let wx = cx * CW + lx as i32;
            let wz = cz * CW + lz as i32;
            if let Some((top, bottom)) = sky_column(seed_extra, wx, wz) {
                let base = lidx(lx, 0, lz);
                const STRIDE: usize = CWU * CWU;
                for y in bottom..=top {
                    let b = if y == top {
                        GRASS
                    } else if y + 2 >= top {
                        DIRT
                    } else {
                        STONE
                    };
                    blk[base + y as usize * STRIDE] = b;
                }
                heights[col] = top;
                biomes[col] = B_PLAINS;
            } else {
                heights[col] = 0;
                biomes[col] = B_MOUNTAIN;
            }
        }
        scatter_ores(&mut blk, seed_extra, cx, cz, &heights);
        for col in 0..CHUNK_AREA {
            let lx = col % CWU;
            let lz = col / CWU;
            let wx = cx * CW + lx as i32;
            let wz = cz * CW + lz as i32;
            let h = heights[col];
            let bm = biomes[col];
            maybe_tree(&mut blk, seed_extra, lx, lz, wx, wz, h, bm);
            maybe_decoration(&mut blk, seed_extra, lx, lz, wx, wz, h);
            place_cane(&mut blk, seed_extra, lx, lz, wx, wz, h, get);
        }
        return blk;
    }
    for col in 0..CHUNK_AREA {
        let lx = col % CWU;
        let lz = col / CWU;
        let wx = cx * CW + lx as i32;
        let wz = cz * CW + lz as i32;
        let h = height_at(seed_extra, wx, wz);
        let bm = biome_at(seed_extra, wx, wz, h);
        heights[col] = h;
        biomes[col] = bm;
        gen_column(&mut blk, seed_extra, lx, lz, wx, wz, h, bm);
    }
    scatter_ores(&mut blk, seed_extra, cx, cz, &heights);
    for col in 0..CHUNK_AREA {
        let lx = col % CWU;
        let lz = col / CWU;
        let wx = cx * CW + lx as i32;
        let wz = cz * CW + lz as i32;
        let h = heights[col];
        let bm = biomes[col];
        maybe_tree(&mut blk, seed_extra, lx, lz, wx, wz, h, bm);
        maybe_decoration(&mut blk, seed_extra, lx, lz, wx, wz, h);
        place_cane(&mut blk, seed_extra, lx, lz, wx, wz, h, get);
    }
    blk
}

/// Top solid ground block y + 1 for a column (for spawns).
pub fn surface_y_noise(seed_extra: i32, wx: i32, wz: i32) -> i32 {
    height_at(seed_extra, wx, wz) + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEST_MODE_LOCK as LOCK;

    #[test]
    fn default_world_spawn_is_stable_and_matches_ps_noise() {
        let _g = LOCK.lock().unwrap();
        crate::mode::reset();
        let (bx, bz) = pick_spawn(0, 8, 8);
        // The default seed's plains spawn is deterministic.
        assert_eq!((bx, bz), pick_spawn(0, 8, 8));
        let h = height_at(0, bx, bz);
        assert!((30..=40).contains(&h), "spawn height {h}");
        assert_eq!(biome_at(0, bx, bz, h), B_PLAINS);
    }

    #[test]
    fn flat_world_is_identical() {
        let _g = LOCK.lock().unwrap();
        crate::mode::set_flat(true);
        let mut get = |_: i32, _: i32, _: i32| AIR;
        let blk = gen_chunk(0, 0, 0, 0, &mut get);
        assert_eq!(blk[lidx(0, 0, 0)], STONE);
        assert_eq!(blk[lidx(0, 1, 0)], DIRT);
        assert_eq!(blk[lidx(0, 2, 0)], DIRT);
        assert_eq!(blk[lidx(0, 3, 0)], GRASS);
        assert_eq!(blk[lidx(0, 4, 0)], AIR);
        crate::mode::reset();
    }

    #[test]
    fn sky_world_is_floating_islands() {
        let _g = LOCK.lock().unwrap();
        crate::mode::reset();
        crate::mode::set_sky(true);
        let (bx, bz) = pick_spawn(0, 8, 8);
        assert_eq!((bx, bz), pick_spawn(0, 8, 8));
        let h = height_at(0, bx, bz);
        assert!((30..=40).contains(&h), "sky spawn height {h}");
        assert_eq!(biome_at(0, bx, bz, h), B_PLAINS);
        let cx = floor_div(bx, 16);
        let cz = floor_div(bz, 16);
        let mut get = |_: i32, _: i32, _: i32| AIR;
        let blk = gen_chunk(0, 0, cx, cz, &mut get);
        let lx = (bx - cx * 16) as usize;
        let lz = (bz - cz * 16) as usize;
        assert_eq!(blk[lidx(lx, h as usize, lz)], GRASS);
        // The island floats: the spawn column is open air at the world floor.
        assert_eq!(blk[lidx(lx, 0, lz)], AIR);
        assert_eq!(blk[lidx(lx, 1, lz)], AIR);
        // Stone core below the dirt/grass cap, and open sky in the neighbourhood.
        let mut stone = 0;
        for col in 0..CHUNK_AREA {
            let x = col % CWU;
            let z = col / CWU;
            if (0..64).any(|y| blk[lidx(x, y, z)] == STONE) {
                stone += 1;
            }
        }
        assert!(stone > 0, "sky island has no stone core");
        let mut sky = 0;
        for dz in -2..=2 {
            for dx in -2..=2 {
                for col in 0..CHUNK_AREA {
                    let x = (cx + dx) * 16 + (col % CWU) as i32;
                    let z = (cz + dz) * 16 + (col / CWU) as i32;
                    if height_at(0, x, z) == 1 {
                        sky += 1;
                    }
                }
            }
        }
        assert!(sky > 0, "sky spawn neighbourhood should touch open sky");
        crate::mode::reset();
    }

    #[test]
    fn sky_chunks_have_all_ores() {
        let _g = LOCK.lock().unwrap();
        crate::mode::reset();
        crate::mode::set_sky(true);
        let (bx, bz) = pick_spawn(0, 8, 8);
        let (cx, cz) = (floor_div(bx, 16), floor_div(bz, 16));
        let mut get = |_: i32, _: i32, _: i32| AIR;
        let (mut coal, mut iron, mut gold, mut diamond) = (0, 0, 0, 0);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let blk = gen_chunk(0, 0, cx + dx, cz + dz, &mut get);
                for &b in blk.iter() {
                    match b {
                        COAL_ORE => coal += 1,
                        IRON_ORE => iron += 1,
                        GOLD_ORE => gold += 1,
                        DIAMOND_ORE => diamond += 1,
                        _ => {}
                    }
                }
            }
        }
        assert!(coal > 0 && iron > 0 && gold > 0 && diamond > 0,
            "sky ores coal={coal} iron={iron} gold={gold} diamond={diamond}");
        assert!(coal > diamond, "coal should be the most common sky ore");
        crate::mode::reset();
    }

    #[test]
    fn chunks_generate_deterministically() {
        let _g = LOCK.lock().unwrap();
        crate::mode::reset();
        let mut get = |_: i32, _: i32, _: i32| AIR;
        let a = gen_chunk(0, 0, 3, -2, &mut get);
        let b = gen_chunk(0, 0, 3, -2, &mut get);
        assert_eq!(&a[..], &b[..]);
        let c = gen_chunk(1, 0, 3, -2, &mut get);
        assert_ne!(&a[..], &c[..]);
        assert!(a.iter().any(|&b| b == STONE));
        assert!(a.iter().any(|&b| b == GRASS || b == SAND || b == SNOW));
    }
}
