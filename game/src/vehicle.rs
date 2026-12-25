//! Boats and minecarts: a small fixed pool of rideable entities for the PS1
//! build. Boats float on water and are driven by WASD when ridden; minecarts
//! sit on RAIL blocks and roll along connected rails. Both drop their item when
//! broken and are saved in the VOXS v25 tail section.

use crate::*;

const MAX_VEH: usize = 6;
pub const KIND_BOAT: u8 = 0;
pub const KIND_CART: u8 = 1;
const REC_BYTES: usize = 16;

static mut USED: [bool; MAX_VEH] = [false; MAX_VEH];
static mut KIND: [u8; MAX_VEH] = [0; MAX_VEH];
static mut DIM: [u8; MAX_VEH] = [0; MAX_VEH];
static mut X: [i32; MAX_VEH] = [0; MAX_VEH];
static mut Y: [i32; MAX_VEH] = [0; MAX_VEH];
static mut Z: [i32; MAX_VEH] = [0; MAX_VEH];
static mut YAW: [u16; MAX_VEH] = [0; MAX_VEH];
static mut VX: [i32; MAX_VEH] = [0; MAX_VEH];
static mut VZ: [i32; MAX_VEH] = [0; MAX_VEH];
static mut RIDING: i8 = -1;
static mut WAKE_T: u16 = 0;
static mut TURN_TARGET: [u16; MAX_VEH] = [0; MAX_VEH];
static mut TURNING: [bool; MAX_VEH] = [false; MAX_VEH];

/// Boat top speed: 1.5x the player's sprinting speed (8.424 blocks/s).
const BOAT_MAX_Q8: i32 = crate::WALK_Q8 * crate::SPRINT_PCT * 3 / 200;
/// High enough to reach BOAT_MAX_Q8 against BOAT_DRAG (drag-only steady speed
/// is about 3500 Q8, comfortably above the 2298 Q8 cap).
const BOAT_ACCEL_Q8: i32 = units::cbps2_q8(3600);
const BOAT_DRAG: i32 = 244;
/// Minecart top speed: 2x the player's sprinting speed (11.224 blocks/s).
const CART_MAX_Q8: i32 = crate::WALK_Q8 * crate::SPRINT_PCT * 2 / 100;
/// High enough to reach CART_MAX_Q8 against CART_DRAG (drag-only steady speed
/// is about 3477 Q8, comfortably above the 3068 Q8 cap).
const CART_ACCEL_Q8: i32 = units::cbps2_q8(3600);
const CART_DRAG: i32 = 244;

pub fn reset() {
    unsafe {
        USED = [false; MAX_VEH];
        RIDING = -1;
        TURNING = [false; MAX_VEH];
    }
}

pub fn reset_session() {
    reset();
}

pub fn count() -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < MAX_VEH {
        if unsafe { USED[i] } {
            n += 1;
        }
        i += 1;
    }
    n
}

pub fn riding() -> i32 {
    unsafe { RIDING as i32 }
}

fn find_free() -> Option<usize> {
    let mut i = 0;
    while i < MAX_VEH {
        if !unsafe { USED[i] } {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn spawn(kind: u8, dim: u8, x: i32, y: i32, z: i32, yaw: u16) -> Option<usize> {
    let i = find_free()?;
    unsafe {
        USED[i] = true;
        KIND[i] = kind;
        DIM[i] = dim;
        X[i] = x;
        Y[i] = y;
        Z[i] = z;
        YAW[i] = yaw & 0x0FFF;
        VX[i] = 0;
        VZ[i] = 0;
    }
    Some(i)
}

/// Place a boat on the water block at (bx, by, bz).
#[optimize(size)]
pub fn spawn_boat_at(bx: i32, by: i32, bz: i32, yaw: u16) -> Option<usize> {
    if !is_water(get_block_i32(bx, by, bz)) {
        return None;
    }
    spawn(
        KIND_BOAT,
        world::dimension(),
        bx * BLOCK + BLOCK / 2,
        (by + 1) * BLOCK - 8,
        bz * BLOCK + BLOCK / 2,
        yaw,
    )
}

/// Place a minecart on the rail block at (bx, by, bz).
pub fn spawn_cart_at(bx: i32, by: i32, bz: i32, yaw: u16) -> Option<usize> {
    if get_block_i32(bx, by, bz) != RAIL {
        return None;
    }
    spawn(
        KIND_CART,
        world::dimension(),
        bx * BLOCK + BLOCK / 2,
        by * BLOCK,
        bz * BLOCK + BLOCK / 2,
        yaw,
    )
}

fn cell_of(i: usize) -> (i32, i32, i32) {
    unsafe {
        (
            world_to_block_x(X[i]),
            world_to_block_y(Y[i] + 4),
            world_to_block_z(Z[i]),
        )
    }
}

pub fn at_cell(dim: u8, bx: i32, by: i32, bz: i32) -> Option<usize> {
    let mut i = 0;
    while i < MAX_VEH {
        if unsafe { USED[i] && DIM[i] == dim } {
            let (vx, vy, vz) = cell_of(i);
            if vx == bx && vy == by && vz == bz {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Approximate ray pick against the vehicle boxes (Q12 direction, world units).
pub fn ray_pick(
    px: i32,
    py: i32,
    pz: i32,
    dx: i32,
    dy: i32,
    dz: i32,
    max_dist: i32,
) -> Option<usize> {
    let dim = world::dimension();
    let mut best: Option<(usize, i32)> = None;
    let mut i = 0;
    while i < MAX_VEH {
        if unsafe { USED[i] && DIM[i] == dim } {
            let cx = unsafe { X[i] };
            let cy = unsafe { Y[i] } + 10;
            let cz = unsafe { Z[i] };
            let rx = cx - px;
            let ry = cy - py;
            let rz = cz - pz;
            let t = (rx * dx + ry * dy + rz * dz) >> 12;
            if t > 0 && t <= max_dist {
                let qx = px + ((dx * t) >> 12);
                let qy = py + ((dy * t) >> 12);
                let qz = pz + ((dz * t) >> 12);
                let ex = cx - qx;
                let ey = cy - qy;
                let ez = cz - qz;
                let r = unsafe {
                    if KIND[i] == KIND_BOAT { 42 } else { 34 }
                };
                if ex * ex + ey * ey + ez * ez <= r * r {
                    if best.map_or(true, |(_, bt)| t < bt) {
                        best = Some((i, t));
                    }
                }
            }
        }
        i += 1;
    }
    best.map(|(i, _)| i)
}

/// Vehicle under the crosshair's hit or place cell.
pub fn near_pick(pick: &Pick, dim: u8) -> Option<usize> {
    if let Some(i) = at_cell(dim, pick.bx, pick.by, pick.bz) {
        return Some(i);
    }
    at_cell(dim, pick.px, pick.py, pick.pz)
}

pub fn mount(i: usize, player: &mut Player) {
    if i >= MAX_VEH || !unsafe { USED[i] } {
        return;
    }
    unsafe {
        RIDING = i as i8;
        player.x = X[i];
        player.y = if KIND[i] == KIND_BOAT {
            Y[i] + 14
        } else {
            Y[i] + 10
        };
        player.z = Z[i];
        player.vy = 0;
        player.on_ground = true;
        player.fall_peak = player.y;
    }
}

pub fn dismount(player: &mut Player) {
    unsafe {
        let i = RIDING;
        if i >= 0 {
            let i = i as usize;
            player.x = X[i];
            player.y = Y[i] + 18;
            player.z = Z[i];
            player.vy = 0;
            player.fall_peak = player.y;
        }
        RIDING = -1;
    }
}

/// Break the vehicle in slot `i`; returns its item and drop position.
pub fn break_vehicle(i: usize) -> Option<(u8, i32, i32, i32)> {
    if i >= MAX_VEH || !unsafe { USED[i] } {
        return None;
    }
    unsafe {
        if RIDING == i as i8 {
            RIDING = -1;
        }
        let item = if KIND[i] == KIND_BOAT { BOAT } else { MINECART };
        let (x, y, z) = (X[i], Y[i] + 12, Z[i]);
        USED[i] = false;
        Some((item, x, y, z))
    }
}

fn axis_sign(v: i32) -> i32 {
    if v > 0 {
        1
    } else if v < 0 {
        -1
    } else {
        0
    }
}

fn clamp_speed(v: &mut i32, max: i32) {
    if *v > max {
        *v = max;
    } else if *v < -max {
        *v = -max;
    }
}

fn drag(v: &mut i32, f: i32) {
    *v = *v * f / 256;
}

/// Advance all vehicles one sim tick. `forward`/`strafe` are the rider's stick
/// axes (-127..127); `player` follows the ridden vehicle.
pub fn tick(player: &mut Player, forward: i32, strafe: i32) {
    let dim = world::dimension();
    let mut i = 0;
    while i < MAX_VEH {
        if unsafe { USED[i] && DIM[i] == dim } {
            let kind = unsafe { KIND[i] };
            if kind == KIND_BOAT {
                step_boat(i, player, forward, strafe, dim);
            } else {
                step_cart(i, player, forward, strafe, dim);
            }
        }
        i += 1;
    }
}

#[inline(never)]
#[optimize(size)]
fn step_boat(i: usize, player: &mut Player, forward: i32, strafe: i32, dim: u8) {
    unsafe {
        let bx = world_to_block_x(X[i]);
        let bz = world_to_block_z(Z[i]);
        let wy = world_to_block_y(Y[i] + 4);
        let water = is_water(get_block_i32(bx, wy, bz));
        if water {
            Y[i] = (wy + 1) * BLOCK - 8;
        } else if is_water(get_block_i32(bx, wy - 1, bz)) {
            Y[i] = wy * BLOCK - 8;
        } else {
            VX[i] = 0;
            VZ[i] = 0;
            if Y[i] > 4 && !aabb_collides_dims(X[i], Y[i] - 8, Z[i], 18, 16) {
                Y[i] -= 4;
            }
            if Y[i] < 0 {
                Y[i] = 0;
            }
            return;
        }
        let on_water = is_water(get_block_i32(bx, world_to_block_y(Y[i] + 4), bz));
        let ridden = RIDING == i as i8;
        if ridden {
            YAW[i] = player.yaw;
        }
        drag(&mut VX[i], BOAT_DRAG);
        drag(&mut VZ[i], BOAT_DRAG);
        if ridden && on_water {
            let f = forward.clamp(-127, 127);
            let s = strafe.clamp(-127, 127);
            let (sy, cy) = (sincos::sin_q12(YAW[i]), sincos::cos_q12(YAW[i]));
            let fc = f * BOAT_ACCEL_Q8 / 127;
            let sc = s * BOAT_ACCEL_Q8 / 127;
            VX[i] += (sy * fc + cy * sc) >> 12;
            VZ[i] += (cy * fc - sy * sc) >> 12;
        }
        clamp_speed(&mut VX[i], BOAT_MAX_Q8);
        clamp_speed(&mut VZ[i], BOAT_MAX_Q8);
        let nx = X[i] + (VX[i] >> 8);
        let nz = Z[i] + (VZ[i] >> 8);
        let nbx = world_to_block_x(nx);
        let nbz = world_to_block_z(nz);
        let nwy = world_to_block_y(Y[i] + 4);
        if is_water(get_block_i32(nbx, nwy, nbz)) {
            X[i] = nx;
            Z[i] = nz;
            if ridden && (VX[i] != 0 || VZ[i] != 0) {
                WAKE_T = WAKE_T.wrapping_add(1);
                if WAKE_T & 7 == 0 {
                    crate::spawn_particles(
                        X[i] - ((VX[i] >> 8) * 3),
                        Y[i] + 4,
                        Z[i] - ((VZ[i] >> 8) * 3),
                        (190, 220, 240),
                        2,
                        WAKE_T as u32,
                        10,
                    );
                }
            }
        } else {
            VX[i] = 0;
            VZ[i] = 0;
        }
        if ridden {
            player.x = X[i];
            player.y = Y[i] + 14;
            player.z = Z[i];
            player.vy = 0;
            player.on_ground = true;
            let _ = dim;
        }
    }
}

fn rail_at(bx: i32, by: i32, bz: i32) -> bool {
    get_block_i32(bx, by, bz) == RAIL
}

fn yaw_for_dir(dx: i32, dz: i32) -> u16 {
    if dx > 0 {
        1024
    } else if dx < 0 {
        3072
    } else if dz > 0 {
        0
    } else {
        2048
    }
}

/// Rotate the player toward `target` by a bounded step; returns true when done.
fn turn_yaw(player: &mut Player, target: u16, step: i32) -> bool {
    let cur = player.yaw as i32;
    let mut diff = ((target as i32) - cur) & 0x0FFF;
    if diff > 2048 {
        diff -= 4096;
    }
    if diff.abs() <= step {
        player.yaw = target & 0x0FFF;
        player.yaw_frac = 0;
        true
    } else {
        player.yaw = ((cur + if diff > 0 { step } else { -step }) & 0x0FFF) as u16;
        player.yaw_frac = 0;
        false
    }
}

#[inline(never)]
#[optimize(size)]
fn step_cart(i: usize, player: &mut Player, forward: i32, strafe: i32, dim: u8) {
    unsafe {
        let bx = world_to_block_x(X[i]);
        let by = world_to_block_y(Y[i] + 4);
        let bz = world_to_block_z(Z[i]);
        if !rail_at(bx, by, bz) {
            VX[i] = 0;
            VZ[i] = 0;
            TURNING[i] = false;
            return;
        }
        Y[i] = by * BLOCK;
        let ridden = RIDING == i as i8;
        // A corner turn rotates the rider's view smoothly toward the new rail
        // direction (about 0.1 s for a 90 degree turn), while the cart model
        // always faces its direction of travel.
        if ridden && TURNING[i] {
            if turn_yaw(player, TURN_TARGET[i], 160) {
                TURNING[i] = false;
            }
        }
        let f = if ridden { forward.clamp(-127, 127) } else { 0 };
        let s = if ridden { strafe.clamp(-127, 127) } else { 0 };
        let (sy, cy) = (
            sincos::sin_q12(player.yaw),
            sincos::cos_q12(player.yaw),
        );
        // World-space input (same axes as the walking controls).
        let ix = sy * f + cy * s;
        let iz = cy * f - sy * s;

        // Starting from rest: pick the connected rail direction closest to the
        // rider's input (not just the look axis, so a corner still starts).
        if VX[i] == 0 && VZ[i] == 0 && f != 0 {
            let mut best = 0i32;
            let mut best_dot = i32::MIN;
            let mut set_x = false;
            if rail_at(bx + 1, by, bz) && ix >= best_dot {
                best_dot = ix;
                best = 1;
                set_x = true;
            }
            if rail_at(bx - 1, by, bz) && -ix >= best_dot {
                best_dot = -ix;
                best = -1;
                set_x = true;
            }
            if rail_at(bx, by, bz + 1) && iz >= best_dot {
                best_dot = iz;
                best = 1;
                set_x = false;
            }
            if rail_at(bx, by, bz - 1) && -iz >= best_dot {
                best_dot = -iz;
                best = -1;
                set_x = false;
            }
            if best != 0 {
                let mag = f.abs().max(8) * CART_ACCEL_Q8 * 2 / 127;
                if set_x {
                    VX[i] = best * mag;
                } else {
                    VZ[i] = best * mag;
                }
                YAW[i] = yaw_for_dir(axis_sign(VX[i]), axis_sign(VZ[i]));
            }
        }

        // Drag, then accelerate along the current rail axis. Keeping the
        // launch impulse above a few Q8 units stops drag from rounding it to
        // zero before the cart has started.
        if VX[i] != 0 && VZ[i] != 0 {
            if VX[i].abs() >= VZ[i].abs() {
                VZ[i] = 0;
            } else {
                VX[i] = 0;
            }
        }
        drag(&mut VX[i], CART_DRAG);
        drag(&mut VZ[i], CART_DRAG);
        if f != 0 {
            if VX[i] != 0 {
                VX[i] += axis_sign(VX[i]) * f * CART_ACCEL_Q8 / 127;
            } else if VZ[i] != 0 {
                VZ[i] += axis_sign(VZ[i]) * f * CART_ACCEL_Q8 / 127;
            }
        }
        clamp_speed(&mut VX[i], CART_MAX_Q8);
        clamp_speed(&mut VZ[i], CART_MAX_Q8);
        if VX[i] != 0 && VZ[i] != 0 {
            if VX[i].abs() >= VZ[i].abs() {
                VZ[i] = 0;
            } else {
                VX[i] = 0;
            }
        }

        // At the centre of a cell with no straight rail ahead, turn onto a
        // perpendicular rail (an L corner) and rotate the rider to face it.
        let cx = bx * BLOCK + BLOCK / 2;
        let cz = bz * BLOCK + BLOCK / 2;
        if VX[i] != 0 {
            let dir = axis_sign(VX[i]);
            let passed = if dir > 0 { X[i] >= cx } else { X[i] <= cx };
            if passed && !rail_at(bx + dir, by, bz) {
                let can_p = rail_at(bx, by, bz + 1);
                let can_m = rail_at(bx, by, bz - 1);
                let pref = axis_sign(iz);
                let chosen = if can_p && can_m {
                    if pref < 0 { -1 } else { 1 }
                } else if can_p {
                    1
                } else if can_m {
                    -1
                } else {
                    0
                };
                if chosen != 0 {
                    let speed = VX[i].abs().max(16);
                    X[i] = cx;
                    VX[i] = 0;
                    VZ[i] = chosen * speed;
                    let target = yaw_for_dir(0, chosen);
                    YAW[i] = target;
                    if ridden {
                        TURN_TARGET[i] = target;
                        TURNING[i] = true;
                    }
                } else {
                    VX[i] = 0;
                    X[i] = cx;
                }
            }
        } else if VZ[i] != 0 {
            let dir = axis_sign(VZ[i]);
            let passed = if dir > 0 { Z[i] >= cz } else { Z[i] <= cz };
            if passed && !rail_at(bx, by, bz + dir) {
                let can_p = rail_at(bx + 1, by, bz);
                let can_m = rail_at(bx - 1, by, bz);
                let pref = axis_sign(ix);
                let chosen = if can_p && can_m {
                    if pref < 0 { -1 } else { 1 }
                } else if can_p {
                    1
                } else if can_m {
                    -1
                } else {
                    0
                };
                if chosen != 0 {
                    let speed = VZ[i].abs().max(16);
                    Z[i] = cz;
                    VZ[i] = 0;
                    VX[i] = chosen * speed;
                    let target = yaw_for_dir(chosen, 0);
                    YAW[i] = target;
                    if ridden {
                        TURN_TARGET[i] = target;
                        TURNING[i] = true;
                    }
                } else {
                    VZ[i] = 0;
                    Z[i] = cz;
                }
            }
        }

        // Move along the chosen axis; stop at the end of the track.
        if VX[i] != 0 {
            let nx = X[i] + (VX[i] >> 8);
            let nbx = world_to_block_x(nx);
            if nbx != bx {
                if rail_at(nbx, by, bz) {
                    X[i] = nx;
                } else {
                    VX[i] = 0;
                    X[i] = cx;
                }
            } else {
                X[i] = nx;
            }
            Z[i] = cz;
            YAW[i] = yaw_for_dir(axis_sign(VX[i]), 0);
        } else if VZ[i] != 0 {
            let nz = Z[i] + (VZ[i] >> 8);
            let nbz = world_to_block_z(nz);
            if nbz != bz {
                if rail_at(bx, by, nbz) {
                    Z[i] = nz;
                } else {
                    VZ[i] = 0;
                    Z[i] = cz;
                }
            } else {
                Z[i] = nz;
            }
            X[i] = cx;
            YAW[i] = yaw_for_dir(0, axis_sign(VZ[i]));
        }

        if ridden {
            player.x = X[i];
            player.y = Y[i] + 10;
            player.z = Z[i];
            player.vy = 0;
            player.on_ground = true;
            let _ = dim;
        }
    }
}

/// Tail save section: count u8, then 16-byte records
/// (dim u8, kind u8, yaw u16, x i32, y i32, z i32).
pub fn save(out: &mut [u8]) -> usize {
    unsafe {
        let mut n = 0u8;
        let mut at = 1usize;
        let mut i = 0;
        while i < MAX_VEH {
            if USED[i] && at + REC_BYTES <= out.len() {
                out[at] = DIM[i];
                out[at + 1] = KIND[i];
                let yaw = YAW[i].to_le_bytes();
                out[at + 2] = yaw[0];
                out[at + 3] = yaw[1];
                let xb = X[i].to_le_bytes();
                let yb = Y[i].to_le_bytes();
                let zb = Z[i].to_le_bytes();
                out[at + 4..at + 8].copy_from_slice(&xb);
                out[at + 8..at + 12].copy_from_slice(&yb);
                out[at + 12..at + 16].copy_from_slice(&zb);
                at += REC_BYTES;
                n += 1;
            }
            i += 1;
        }
        if out.is_empty() {
            return 0;
        }
        out[0] = n;
        at
    }
}

pub fn load(src: &[u8]) {
    reset();
    if src.is_empty() {
        return;
    }
    let count = (src[0] as usize).min(MAX_VEH);
    let mut at = 1usize;
    let mut r = 0;
    while r < count {
        if at + REC_BYTES > src.len() {
            break;
        }
        let dim = src[at];
        let kind = src[at + 1];
        if dim <= world::DIM_VOID && kind <= KIND_CART {
            if let Some(i) = find_free() {
                let yaw = u16::from_le_bytes([src[at + 2], src[at + 3]]);
                let x = i32::from_le_bytes([src[at + 4], src[at + 5], src[at + 6], src[at + 7]]);
                let y = i32::from_le_bytes([src[at + 8], src[at + 9], src[at + 10], src[at + 11]]);
                let z = i32::from_le_bytes([src[at + 12], src[at + 13], src[at + 14], src[at + 15]]);
                unsafe {
                    USED[i] = true;
                    DIM[i] = dim;
                    KIND[i] = kind;
                    YAW[i] = yaw & 0x0FFF;
                    X[i] = x;
                    Y[i] = y;
                    Z[i] = z;
                    VX[i] = 0;
                    VZ[i] = 0;
                }
            }
        }
        at += REC_BYTES;
        r += 1;
    }
}

/// Draw the current dimension's vehicles.
#[inline(never)]
#[optimize(size)]
pub fn render(cam: &Camera, count: &mut usize) {
    let dim = world::dimension();
    let mut i = 0;
    while i < MAX_VEH {
        if unsafe { USED[i] && DIM[i] == dim } {
            let (x, y, z) = (unsafe { X[i] }, unsafe { Y[i] }, unsafe { Z[i] });
            let yaw = unsafe { YAW[i] };
            let (sy, cy) = (sincos::sin_q12(yaw), sincos::cos_q12(yaw));
            let along_x = sy.abs() >= cy.abs();
            let kind = unsafe { KIND[i] };
            if kind == KIND_BOAT {
                let wood = (150, 105, 62);
                let dark = (105, 72, 42);
                if along_x {
                    emit_box(cam, x - 32, y + 2, z - 20, x + 32, y + 14, z + 20, wood, count);
                    emit_box(cam, x - 24, y + 10, z - 14, x + 24, y + 16, z + 14, dark, count);
                } else {
                    emit_box(cam, x - 20, y + 2, z - 32, x + 20, y + 14, z + 32, wood, count);
                    emit_box(cam, x - 14, y + 10, z - 24, x + 14, y + 16, z + 24, dark, count);
                }
            } else {
                let iron = (156, 160, 168);
                let dark = (78, 82, 90);
                emit_box(cam, x - 22, y + 4, z - 22, x + 22, y + 20, z + 22, iron, count);
                emit_box(cam, x - 15, y + 14, z - 15, x + 15, y + 20, z + 15, dark, count);
                emit_box(cam, x - 22, y, z - 20, x - 16, y + 7, z - 14, dark, count);
                emit_box(cam, x + 16, y, z - 20, x + 22, y + 7, z - 14, dark, count);
                emit_box(cam, x - 22, y, z + 14, x - 16, y + 7, z + 20, dark, count);
                emit_box(cam, x + 16, y, z + 14, x + 22, y + 7, z + 20, dark, count);
            }
        }
        i += 1;
    }
}
