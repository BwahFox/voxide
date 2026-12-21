//! Primed TNT entities for the PC port: fuse, fall, blast effects.
//! Block damage is queued through `shim::request_explosion` and applied by the
//! simulation as a ray blast using the shared `blast` module.

use crate::shim;
use crate::world_to_block_x;
use crate::{blast, mob, units, BLOCK, EYE_HEIGHT, PLAYER_HEIGHT, PLAYER_HALF_W};

pub const FUSE_FULL: i32 = units::java_ticks(blast::FUSE_JAVA_TICKS);
pub const POWER: i32 = 4;
const MAX_TNT: usize = 32;
const GRAVITY_Q8: i32 = units::cbps2_q8(1600);
const DRAG: i32 = 441;
const KICK_UP_Q8: i32 = units::cbps_q8(400);
const KICK_SIDE_Q8: i32 = units::cbps_q8(40);
const HALF_W: i32 = 31;
const HEIGHT: i32 = 62;
const GROUND_FRICTION_256: i32 = 227;
const LOST_TICKS: u16 = 120;
const MAX_SPEED_Q8: i32 = units::cbps_q8(2000);

static mut USED: [bool; MAX_TNT] = [false; MAX_TNT];
static mut LIVE: u8 = 0;
static mut X: [i32; MAX_TNT] = [0; MAX_TNT];
static mut Y: [i32; MAX_TNT] = [0; MAX_TNT];
static mut Z: [i32; MAX_TNT] = [0; MAX_TNT];
static mut FX: [i32; MAX_TNT] = [0; MAX_TNT];
static mut FY: [i32; MAX_TNT] = [0; MAX_TNT];
static mut FZ: [i32; MAX_TNT] = [0; MAX_TNT];
static mut VX: [i32; MAX_TNT] = [0; MAX_TNT];
static mut VY: [i32; MAX_TNT] = [0; MAX_TNT];
static mut VZ: [i32; MAX_TNT] = [0; MAX_TNT];
static mut FUSE: [u16; MAX_TNT] = [0; MAX_TNT];
static mut PENDING: [bool; MAX_TNT] = [false; MAX_TNT];
static mut PEND_X: [i32; MAX_TNT] = [0; MAX_TNT];
static mut PEND_Y: [i32; MAX_TNT] = [0; MAX_TNT];
static mut PEND_Z: [i32; MAX_TNT] = [0; MAX_TNT];
static mut GROUND: [bool; MAX_TNT] = [false; MAX_TNT];
static mut LOST: [u16; MAX_TNT] = [0; MAX_TNT];
static mut SALT: u32 = 0x1234_5679;
static mut TICK: u32 = 0;

pub static mut PLAYER_POS: (i32, i32, i32) = (0, 0, 0);
static mut KICK: (i32, i32, i32) = (0, 0, 0);

fn rnd() -> u32 {
    unsafe {
        let mut x = SALT;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        SALT = x;
        x >> 4
    }
}

pub fn reset() {
    unsafe {
        USED = [false; MAX_TNT];
        LIVE = 0;
        PENDING = [false; MAX_TNT];
        KICK = (0, 0, 0);
    }
}

pub fn reset_session() {
    reset();
    unsafe {
        SALT = 0x1234_5679;
        LOST = [0; MAX_TNT];
        GROUND = [false; MAX_TNT];
        PLAYER_POS = (0, 0, 0);
        TICK = 0;
    }
}

fn release(i: usize) {
    unsafe {
        if USED[i] {
            USED[i] = false;
            PENDING[i] = false;
            LIVE = LIVE.saturating_sub(1);
        }
    }
}

/// Light a TNT block with `fuse` sim ticks.
pub fn prime(x: i32, y: i32, z: i32, fuse: i32) -> bool {
    if !spawn(x, y, z, fuse) {
        return false;
    }
    if shim::get_block_i32(x, y, z) == crate::TNT {
        shim::set_block_i32(x, y, z, crate::AIR);
        shim::record_edit(x, y, z, crate::AIR);
    }
    true
}

pub fn spawn(x: i32, y: i32, z: i32, fuse: i32) -> bool {
    for i in 0..MAX_TNT {
        if !unsafe { USED[i] } {
            let a = (rnd() & 0xFFF) as u16;
            let (s, c) = (psx_math::sincos::sin_q12(a), psx_math::sincos::cos_q12(a));
            unsafe {
                USED[i] = true;
                LIVE += 1;
                X[i] = x * BLOCK + BLOCK / 2;
                Y[i] = y * BLOCK;
                Z[i] = z * BLOCK + BLOCK / 2;
                FX[i] = 0;
                FY[i] = 0;
                FZ[i] = 0;
                VX[i] = -(s * KICK_SIDE_Q8) >> 12;
                VY[i] = KICK_UP_Q8;
                VZ[i] = -(c * KICK_SIDE_Q8) >> 12;
                FUSE[i] = fuse.clamp(1, u16::MAX as i32) as u16;
                PENDING[i] = false;
                GROUND[i] = false;
                LOST[i] = 0;
            }
            shim::sfx::sapper_hiss();
            return true;
        }
    }
    false
}

pub fn live_count() -> u32 {
    unsafe { LIVE as u32 }
}

pub fn tick() {
    unsafe {
        if LIVE == 0 {
            return;
        }
        TICK = TICK.wrapping_add(1);
        let mut i = 0;
        while i < MAX_TNT {
            if USED[i] {
                step(i);
            }
            i += 1;
        }
    }
}

fn mark_pending(i: usize) {
    unsafe {
        if !PENDING[i] {
            PEND_X[i] = X[i];
            PEND_Y[i] = Y[i];
            PEND_Z[i] = Z[i];
            PENDING[i] = true;
        }
    }
}

fn try_pending(i: usize) {
    unsafe {
        if detonate_at(PEND_X[i], PEND_Y[i] + 4, PEND_Z[i], i) {
            release(i);
        }
    }
}

fn step(i: usize) {
    unsafe {
        if PENDING[i] {
            try_pending(i);
            return;
        }
        if !shim::with_world(|w| {
            let bx = world_to_block_x(X[i]);
            let bz = world_to_block_x(Z[i]);
            let key = crate::world::World::key(w.dim, bx, bz);
            w.chunks.contains_key(&key)
        }) {
            LOST[i] += 1;
            if LOST[i] > LOST_TICKS || Y[i] < -4 * BLOCK {
                release(i);
            }
            return;
        }
        LOST[i] = 0;
        if Y[i] < -4 * BLOCK {
            release(i);
            return;
        }
        VY[i] -= GRAVITY_Q8;
        let qx = VX[i] + FX[i];
        FX[i] = qx & 255;
        let nx = X[i] + (qx >> 8);
        if shim::aabb_collides_dims(nx, Y[i], Z[i], HALF_W, HEIGHT) {
            VX[i] = 0;
            FX[i] = 0;
        } else {
            X[i] = nx;
        }
        let qz = VZ[i] + FZ[i];
        FZ[i] = qz & 255;
        let nz = Z[i] + (qz >> 8);
        if shim::aabb_collides_dims(X[i], Y[i], nz, HALF_W, HEIGHT) {
            VZ[i] = 0;
            FZ[i] = 0;
        } else {
            Z[i] = nz;
        }
        let qy = VY[i] + FY[i];
        FY[i] = qy & 255;
        let ny = Y[i] + (qy >> 8);
        GROUND[i] = false;
        if shim::aabb_collides_dims(X[i], ny, Z[i], HALF_W, HEIGHT) {
            if VY[i] < 0 {
                GROUND[i] = true;
            }
            VY[i] = 0;
            FY[i] = 0;
        } else {
            Y[i] = ny;
        }
        VX[i] -= (VX[i] * DRAG) >> 16;
        VY[i] -= (VY[i] * DRAG) >> 16;
        VZ[i] -= (VZ[i] * DRAG) >> 16;
        if GROUND[i] {
            VX[i] = VX[i] * GROUND_FRICTION_256 >> 8;
            VZ[i] = VZ[i] * GROUND_FRICTION_256 >> 8;
        }
        if FUSE[i] % 20 == 0 {
            shim::spawn_particles(
                X[i],
                Y[i] + HEIGHT + 8,
                Z[i],
                (70, 70, 70),
                1,
                i as u32 + FUSE[i] as u32,
                6,
            );
        }
        if FUSE[i] > 1 {
            FUSE[i] -= 1;
        } else {
            mark_pending(i);
            try_pending(i);
        }
    }
}

fn detonate_at(x: i32, y: i32, z: i32, skip: usize) -> bool {
    let seed = unsafe { TICK }
        .wrapping_mul(2_654_435_761)
        .wrapping_add((x ^ (z << 7)) as u32);
    if !crate::world::explode(x, y, z, POWER, seed) {
        return false;
    }
    explosion_effects(x, y, z, POWER, skip);
    true
}

pub fn explosion_effects(x: i32, y: i32, z: i32, power: i32, skip: usize) {
    shim::sfx::explode();
    shim::spawn_particles(x, y + BLOCK / 2, z, (250, 190, 70), 12, (x ^ z) as u32 ^ 0x55, 30);
    shim::spawn_particles(x, y + BLOCK / 2, z, (96, 84, 72), 26, (x ^ z) as u32, 46);
    mob::blast_mobs(x, y, z, power);
    let p = unsafe { PLAYER_POS };
    if let Some(h) = hit_on(
        power,
        (x, y, z),
        p,
        PLAYER_HALF_W,
        PLAYER_HEIGHT,
        EYE_HEIGHT,
        true,
    ) {
        mob::blast_hazard(h.dmg);
        unsafe {
            KICK.0 += h.kx;
            KICK.1 += h.ky;
            KICK.2 += h.kz;
        }
    }
    let mut i = 0;
    while i < MAX_TNT {
        if i != skip && unsafe { USED[i] } {
            let pos = unsafe { (X[i], Y[i], Z[i]) };
            if let Some(h) = hit_on(power, (x, y, z), pos, HALF_W, HEIGHT, 0, false) {
                unsafe {
                    VX[i] = (VX[i] + h.kx * 64 / 3).clamp(-MAX_SPEED_Q8, MAX_SPEED_Q8);
                    VY[i] = (VY[i] + h.ky * 64 / 3).clamp(-MAX_SPEED_Q8, MAX_SPEED_Q8);
                    VZ[i] = (VZ[i] + h.kz * 64 / 3).clamp(-MAX_SPEED_Q8, MAX_SPEED_Q8);
                }
            }
        }
        i += 1;
    }
}

pub fn take_kick() -> (i32, i32, i32) {
    unsafe {
        let k = KICK;
        KICK = (0, 0, 0);
        k
    }
}

pub struct Hit {
    pub dmg: i32,
    pub kx: i32,
    pub ky: i32,
    pub kz: i32,
}

fn stops_sight(bx: i32, by: i32, bz: i32) -> bool {
    let b = shim::get_block_i32(bx, by, bz);
    b != crate::AIR
        && !crate::is_water(b)
        && !crate::is_lava(b)
        && !crate::world::is_cross_plant(b)
        && !shim::is_small_block(b)
}

pub fn hit_on(
    power: i32,
    centre: (i32, i32, i32),
    pos: (i32, i32, i32),
    half_w: i32,
    height: i32,
    eye: i32,
    cover: bool,
) -> Option<Hit> {
    let (dx, dy, dz) = (pos.0 - centre.0, pos.1 - centre.1, pos.2 - centre.2);
    let reach = 2 * power * BLOCK;
    if dx.abs() >= reach || dy.abs() >= reach || dz.abs() >= reach {
        return None;
    }
    let dist = psx_math::int32::isqrt_u32((dx * dx + dy * dy + dz * dz) as u32) as i32;
    let prox = blast::proximity_q8(power, dist)?;
    let seen = if cover {
        blast::exposure_q8(centre, pos, half_w, height, &mut stops_sight)
    } else {
        256
    };
    let impact = prox * seen >> 8;
    if impact <= 0 {
        return None;
    }
    let (kx, ky, kz) = blast::knockback_q8(dx, dy + eye, dz, impact);
    Some(Hit {
        dmg: blast::damage_from_impact(power, impact),
        kx,
        ky,
        kz,
    })
}

#[derive(Copy, Clone)]
pub struct TntView {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub flash: bool,
}

pub fn views() -> Vec<TntView> {
    let mut out = Vec::new();
    for i in 0..MAX_TNT {
        unsafe {
            if USED[i] {
                out.push(TntView {
                    x: X[i],
                    y: Y[i],
                    z: Z[i],
                    flash: blast::flashing(FUSE[i] as u32),
                });
            }
        }
    }
    out
}
