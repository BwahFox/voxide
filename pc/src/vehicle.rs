//! Boats and minecarts, ported from game/src/vehicle.rs (fixed-point physics
//! and save tail layout match PS1). Vehicles live in the save's vehicle list;
//! the rider index is runtime state owned by `Game`.

use crate::bstate;
use crate::save::{Player, WorldSave};
use crate::world::World;
use crate::{
    is_water, world_to_block_x, world_to_block_y, world_to_block_z, BLOCK,
};
use psx_math::sincos::{cos_q12, sin_q12};

pub const MAX_VEH: usize = 6;
pub const KIND_BOAT: u8 = 0;
pub const KIND_CART: u8 = 1;
pub const REC_BYTES: usize = 16;

const WALK_Q8: i32 = crate::units::cbps_q8(432);
const SPRINT_PCT: i32 = 130;
const BOAT_MAX_Q8: i32 = WALK_Q8 * SPRINT_PCT * 3 / 200;
const BOAT_ACCEL_Q8: i32 = crate::units::cbps2_q8(3600);
const BOAT_DRAG: i32 = 244;
const CART_MAX_Q8: i32 = WALK_Q8 * SPRINT_PCT * 2 / 100;
const CART_ACCEL_Q8: i32 = crate::units::cbps2_q8(3600);
/// Rolling friction: 252/256 per tick keeps coasting momentum for several
/// seconds (244 bled it out in about a third of a second).
const CART_DRAG: i32 = 252;
/// Below this speed an unpowered cart settles to rest instead of creeping.
const CART_STOP_Q8: i32 = 32;
const CART_GRAV_Q8: i32 = crate::units::cbps2_q8(1800);
const CART_GRAV_CAP_Q8: i32 = CART_MAX_Q8 * 3 / 2;

#[derive(Copy, Clone, Debug)]
pub struct Vehicle {
    pub dim: u8,
    pub kind: u8,
    pub yaw: u16,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    // Runtime (not serialized).
    pub vx: i32,
    pub vz: i32,
    pub turn_target: u16,
    pub turning: bool,
    pub wake_t: u16,
}

impl Vehicle {
    pub fn new(dim: u8, kind: u8, x: i32, y: i32, z: i32, yaw: u16) -> Self {
        Self {
            dim,
            kind,
            yaw: yaw & 0x0FFF,
            x,
            y,
            z,
            vx: 0,
            vz: 0,
            turn_target: 0,
            turning: false,
            wake_t: 0,
        }
    }
}

/// Fixed-point rail helpers shared with PC placement/break code.
pub fn rail_port_level(b: u8, cy: i32, dir: u8) -> Option<i32> {
    let s = bstate::rail_state(b);
    match s {
        0 => Some(cy),
        1 => {
            if dir & 1 == 0 {
                Some(cy)
            } else {
                None
            }
        }
        2 => {
            if dir & 1 == 1 {
                Some(cy)
            } else {
                None
            }
        }
        _ => {
            let sd = (s - 3) & 3;
            if sd == dir {
                Some(cy + 1)
            } else if (sd ^ 2) == dir {
                Some(cy)
            } else {
                None
            }
        }
    }
}

pub fn rail_connect(
    world: &World,
    dim: u8,
    x: i32,
    y: i32,
    z: i32,
    b: u8,
    dir: u8,
) -> Option<(i32, i32, i32)> {
    let level = rail_port_level(b, y, dir)?;
    let dx = bstate::FDX[dir as usize];
    let dz = bstate::FDZ[dir as usize];
    let back = dir ^ 2;
    let n0 = world.get(dim, x + dx, level, z + dz);
    if bstate::is_rail(n0) && rail_port_level(n0, level, back) == Some(level) {
        return Some((x + dx, level, z + dz));
    }
    let low = level - 1;
    let n1 = world.get(dim, x + dx, low, z + dz);
    if bstate::is_rail(n1) && rail_port_level(n1, low, back) == Some(level) {
        return Some((x + dx, low, z + dz));
    }
    None
}

/// Pick the state number for a rail at `(x,y,z)`.
pub fn rail_desired_state(world: &World, dim: u8, x: i32, y: i32, z: i32, keep: u8) -> u8 {
    let mut d = 0u8;
    while d < 4 {
        let dx = bstate::FDX[d as usize];
        let dz = bstate::FDZ[d as usize];
        let nb = world.get(dim, x + dx, y + 1, z + dz);
        let back = d ^ 2;
        if bstate::is_rail(nb) && rail_port_level(nb, y + 1, back) == Some(y + 1) {
            return 3 + d;
        }
        d += 1;
    }
    let mut has_x = false;
    let mut has_z = false;
    d = 0;
    while d < 4 {
        let dx = bstate::FDX[d as usize];
        let dz = bstate::FDZ[d as usize];
        let nb = world.get(dim, x + dx, y, z + dz);
        let back = d ^ 2;
        if bstate::is_rail(nb) && rail_port_level(nb, y, back) == Some(y) {
            if d == 1 || d == 3 {
                has_x = true;
            } else {
                has_z = true;
            }
        }
        d += 1;
    }
    if has_x && has_z {
        0
    } else if has_x {
        2
    } else if has_z {
        1
    } else if keep < 3 {
        keep
    } else {
        0
    }
}

pub fn rail_surface_y(b: u8, bx: i32, by: i32, bz: i32, wx: i32, wz: i32) -> i32 {
    let base = by * BLOCK;
    match bstate::rail_state(b) {
        3 => base + (wz - bz * BLOCK).clamp(0, BLOCK),
        4 => base + (wx - bx * BLOCK).clamp(0, BLOCK),
        5 => base + ((bz + 1) * BLOCK - wz).clamp(0, BLOCK),
        6 => base + ((bx + 1) * BLOCK - wx).clamp(0, BLOCK),
        _ => base,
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

fn drag(v: &mut i32, f: i32) {
    *v = *v * f / 256;
}

pub fn spawn_vehicle(
    save: &mut WorldSave,
    world: &World,
    kind: u8,
    x: i32,
    y: i32,
    z: i32,
    yaw: u16,
) -> Option<usize> {
    if save.vehicles.len() >= MAX_VEH {
        return None;
    }
    save.vehicles
        .push(Vehicle::new(world.dim, kind, x, y, z, yaw));
    Some(save.vehicles.len() - 1)
}

pub fn spawn_boat_at(
    save: &mut WorldSave,
    world: &World,
    bx: i32,
    by: i32,
    bz: i32,
    yaw: u16,
) -> Option<usize> {
    if !is_water(world.get(world.dim, bx, by, bz)) {
        return None;
    }
    spawn_vehicle(
        save,
        world,
        KIND_BOAT,
        bx * BLOCK + BLOCK / 2,
        (by + 1) * BLOCK - 8,
        bz * BLOCK + BLOCK / 2,
        yaw,
    )
}

pub fn spawn_cart_at(
    save: &mut WorldSave,
    world: &World,
    bx: i32,
    by: i32,
    bz: i32,
    yaw: u16,
) -> Option<usize> {
    let b = world.get(world.dim, bx, by, bz);
    if !bstate::is_rail(b) {
        return None;
    }
    let wx = bx * BLOCK + BLOCK / 2;
    let wz = bz * BLOCK + BLOCK / 2;
    spawn_vehicle(
        save,
        world,
        KIND_CART,
        wx,
        rail_surface_y(b, bx, by, bz, wx, wz),
        wz,
        yaw,
    )
}

fn cell_of(v: &Vehicle) -> (i32, i32, i32) {
    (
        world_to_block_x(v.x),
        world_to_block_y(v.y),
        world_to_block_z(v.z),
    )
}

pub fn at_cell(vehicles: &[Vehicle], dim: u8, bx: i32, by: i32, bz: i32) -> Option<usize> {
    for (i, v) in vehicles.iter().enumerate() {
        if v.dim == dim {
            let (vx, vy, vz) = cell_of(v);
            if vx == bx && vy == by && vz == bz {
                return Some(i);
            }
        }
    }
    None
}

pub fn ray_pick(
    vehicles: &[Vehicle],
    dim: u8,
    px: i32,
    py: i32,
    pz: i32,
    dx: i32,
    dy: i32,
    dz: i32,
    max_dist: i32,
) -> Option<usize> {
    let mut best: Option<(usize, i32)> = None;
    for (i, v) in vehicles.iter().enumerate() {
        if v.dim != dim {
            continue;
        }
        let cx = v.x;
        let cy = v.y + 10;
        let cz = v.z;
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
            let r = if v.kind == KIND_BOAT { 42 } else { 34 };
            if ex * ex + ey * ey + ez * ez <= r * r {
                if best.map_or(true, |(_, bt)| t < bt) {
                    best = Some((i, t));
                }
            }
        }
    }
    best.map(|(i, _)| i)
}

pub fn near_pick(vehicles: &[Vehicle], pick: &crate::world::Pick, dim: u8) -> Option<usize> {
    if let Some(i) = at_cell(vehicles, dim, pick.bx, pick.by, pick.bz) {
        return Some(i);
    }
    at_cell(vehicles, dim, pick.px, pick.py, pick.pz)
}

pub fn mount(
    vehicles: &[Vehicle],
    i: usize,
    player: &mut Player,
    riding: &mut i8,
) {
    if i >= vehicles.len() {
        return;
    }
    let v = &vehicles[i];
    *riding = i as i8;
    player.x = v.x;
    player.y = v.y + if v.kind == KIND_BOAT { 14 } else { 10 };
    player.z = v.z;
    player.vy = 0;
    player.on_ground = true;
    player.fall_peak = player.y;
}

pub fn dismount(vehicles: &[Vehicle], player: &mut Player, riding: &mut i8) {
    let i = *riding;
    if i >= 0 && (i as usize) < vehicles.len() {
        let v = &vehicles[i as usize];
        player.x = v.x;
        player.y = v.y + 18;
        player.z = v.z;
        player.vy = 0;
        player.fall_peak = player.y;
    }
    *riding = -1;
}

pub fn break_vehicle(
    vehicles: &mut Vec<Vehicle>,
    riding: &mut i8,
    i: usize,
) -> Option<(u8, i32, i32, i32)> {
    if i >= vehicles.len() {
        return None;
    }
    if *riding == i as i8 {
        *riding = -1;
    } else if *riding > i as i8 {
        *riding -= 1;
    }
    let v = vehicles.remove(i);
    let item = if v.kind == KIND_BOAT { crate::BOAT } else { crate::MINECART };
    Some((item, v.x, v.y + 12, v.z))
}

pub fn drop_cart_at_cell(
    save: &mut WorldSave,
    riding: &mut i8,
    dim: u8,
    bx: i32,
    by: i32,
    bz: i32,
) -> Option<(u8, i32, i32, i32)> {
    if let Some(i) = at_cell(&save.vehicles, dim, bx, by, bz) {
        break_vehicle(&mut save.vehicles, riding, i)
    } else {
        None
    }
}

#[inline(never)]
fn step_boat(
    v: &mut Vehicle,
    world: &World,
    player: &mut Player,
    ridden: bool,
    forward: i32,
    strafe: i32,
    dim: u8,
) {
    let bx = world_to_block_x(v.x);
    let bz = world_to_block_z(v.z);
    let wy = world_to_block_y(v.y + 4);
    let water = is_water(world.get(dim, bx, wy, bz));
    if water {
        v.y = (wy + 1) * BLOCK - 8;
    } else if is_water(world.get(dim, bx, wy - 1, bz)) {
        v.y = wy * BLOCK - 8;
    } else {
        v.vx = 0;
        v.vz = 0;
        if v.y > 4 && !world.aabb_collides_dims(v.x, v.y - 8, v.z, 18, 16) {
            v.y -= 4;
        }
        if v.y < 0 {
            v.y = 0;
        }
        return;
    }
    let on_water = is_water(world.get(dim, bx, world_to_block_y(v.y), bz));
    if ridden {
        v.yaw = player.yaw & 0x0FFF;
    }
    drag(&mut v.vx, BOAT_DRAG);
    drag(&mut v.vz, BOAT_DRAG);
    if ridden && on_water {
        let f = forward.clamp(-127, 127);
        let s = strafe.clamp(-127, 127);
        let (sy, cy) = (sin_q12(v.yaw), cos_q12(v.yaw));
        let fc = f * BOAT_ACCEL_Q8 / 127;
        let sc = s * BOAT_ACCEL_Q8 / 127;
        v.vx += (sy * fc + cy * sc) >> 12;
        v.vz += (cy * fc - sy * sc) >> 12;
    }
    v.vx = v.vx.clamp(-BOAT_MAX_Q8, BOAT_MAX_Q8);
    v.vz = v.vz.clamp(-BOAT_MAX_Q8, BOAT_MAX_Q8);
    let nx = v.x + (v.vx >> 8);
    let nz = v.z + (v.vz >> 8);
    let nbx = world_to_block_x(nx);
    let nbz = world_to_block_z(nz);
    let nwy = world_to_block_y(v.y + 4);
    if is_water(world.get(dim, nbx, nwy, nbz)) {
        v.x = nx;
        v.z = nz;
        if ridden && (v.vx != 0 || v.vz != 0) {
            v.wake_t = v.wake_t.wrapping_add(1);
            if v.wake_t & 7 == 0 {
                crate::shim::spawn_particles(
                    v.x - ((v.vx >> 8) * 3),
                    v.y + 4,
                    v.z - ((v.vz >> 8) * 3),
                    (190, 220, 240),
                    2,
                    v.wake_t as u32,
                    10,
                );
            }
        }
    } else {
        v.vx = 0;
        v.vz = 0;
    }
}

fn find_rail_cell(world: &World, dim: u8, wx: i32, wz: i32, wy: i32) -> Option<(i32, i32, i32, u8)> {
    let cx = world_to_block_x(wx);
    let cz = world_to_block_z(wz);
    let fy = world_to_block_y(wy);
    let mut best: Option<(i32, (i32, i32, i32, u8))> = None;
    for k in 0..3 {
        let cy = if k == 0 {
            fy
        } else if k == 1 {
            fy - 1
        } else {
            fy + 1
        };
        if cy >= 0 && cy < crate::terrain::CH {
            let b = world.get(dim, cx, cy, cz);
            if bstate::is_rail(b) {
                let sy = rail_surface_y(b, cx, cy, cz, wx, wz);
                let d = (sy - wy).abs();
                if d <= BLOCK && best.map_or(true, |(bd, _)| d < bd) {
                    best = Some((d, (cx, cy, cz, b)));
                }
            }
        }
    }
    best.map(|(_, c)| c)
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

fn turn_yaw(player: &mut Player, target: u16, step: i32) -> bool {
    let cur = player.yaw as i32;
    let mut diff = ((target as i32) - cur) & 0x0FFF;
    if diff > 2048 {
        diff -= 4096;
    }
    if diff.abs() <= step {
        player.yaw = target & 0x0FFF;
        true
    } else {
        player.yaw = ((cur + if diff > 0 { step } else { -step }) & 0x0FFF) as u16;
        false
    }
}

#[inline(never)]
fn step_cart(
    v: &mut Vehicle,
    world: &World,
    player: &mut Player,
    ridden: bool,
    forward: i32,
    strafe: i32,
    dim: u8,
) {
    let Some((mut bx, mut by, mut bz, mut b)) =
        find_rail_cell(world, dim, v.x, v.z, v.y)
    else {
        v.vx = 0;
        v.vz = 0;
        v.turning = false;
        return;
    };
    v.y = rail_surface_y(b, bx, by, bz, v.x, v.z);
    if ridden && v.turning {
        if turn_yaw(player, v.turn_target, 160) {
            v.turning = false;
        }
    }
    let f = if ridden { forward.clamp(-127, 127) } else { 0 };
    let s = if ridden { strafe.clamp(-127, 127) } else { 0 };
    let (sy, cy) = (sin_q12(player.yaw), cos_q12(player.yaw));
    let ix = sy * f + cy * s;
    let iz = cy * f - sy * s;
    if v.vx == 0 && v.vz == 0 {
        let mut best_dir = 0xFFu8;
        let mut best_dot = i32::MIN;
        if f != 0 {
            for d in 0..4u8 {
                if rail_connect(world, dim, bx, by, bz, b, d).is_some() {
                    let dot = ix * bstate::FDX[d as usize] + iz * bstate::FDZ[d as usize];
                    if dot >= best_dot {
                        best_dot = dot;
                        best_dir = d;
                    }
                }
            }
        } else if let Some(sd) = bstate::rail_slope_dir(b) {
            let down = sd ^ 2;
            if rail_connect(world, dim, bx, by, bz, b, down).is_some() {
                best_dir = down;
            }
        }
        if best_dir != 0xFF {
            let mag = if f != 0 {
                f.abs().max(8) * CART_ACCEL_Q8 * 2 / 127
            } else {
                CART_GRAV_Q8 * 2
            };
            v.vx = 0;
            v.vz = 0;
            match best_dir {
                0 => v.vz = mag,
                1 => v.vx = mag,
                2 => v.vz = -mag,
                _ => v.vx = -mag,
            }
            v.yaw = yaw_for_dir(
                bstate::FDX[best_dir as usize],
                bstate::FDZ[best_dir as usize],
            );
        }
    }
    if v.vx != 0 || v.vz != 0 {
        if v.vx != 0 && v.vz != 0 {
            if v.vx.abs() >= v.vz.abs() {
                v.vz = 0;
            } else {
                v.vx = 0;
            }
        }
        let dir = if v.vx > 0 {
            1u8
        } else if v.vx < 0 {
            3u8
        } else if v.vz > 0 {
            0u8
        } else {
            2u8
        };
        drag(&mut v.vx, CART_DRAG);
        drag(&mut v.vz, CART_DRAG);
        let mut sp = if v.vx != 0 { v.vx.abs() } else { v.vz.abs() };
        let had_over = sp > CART_MAX_Q8;
        if f != 0 && sp < CART_MAX_Q8 {
            let add = f * CART_ACCEL_Q8 / 127;
            if v.vx != 0 {
                v.vx += axis_sign(v.vx) * add;
            } else if v.vz != 0 {
                v.vz += axis_sign(v.vz) * add;
            }
            sp = if v.vx != 0 { v.vx.abs() } else { v.vz.abs() };
        }
        let mut on_down = false;
        if let Some(sd) = bstate::rail_slope_dir(b) {
            if dir == sd {
                let nsp = sp - CART_GRAV_Q8;
                let sign = if v.vx != 0 { axis_sign(v.vx) } else { axis_sign(v.vz) };
                if nsp <= 0 {
                    v.vx = 0;
                    v.vz = 0;
                    sp = 0;
                } else if v.vx != 0 {
                    v.vx = sign * nsp;
                    sp = nsp;
                } else {
                    v.vz = sign * nsp;
                    sp = nsp;
                }
            } else if dir == (sd ^ 2) {
                on_down = true;
                let nsp = (sp + CART_GRAV_Q8).min(CART_GRAV_CAP_Q8);
                let sign = if v.vx != 0 { axis_sign(v.vx) } else { axis_sign(v.vz) };
                if v.vx != 0 {
                    v.vx = sign * nsp;
                } else {
                    v.vz = sign * nsp;
                }
                sp = nsp;
            }
        }
        let limit = if on_down || had_over {
            CART_GRAV_CAP_Q8
        } else {
            CART_MAX_Q8
        };
        if sp > limit {
            let sign = if v.vx != 0 { axis_sign(v.vx) } else { axis_sign(v.vz) };
            if v.vx != 0 {
                v.vx = sign * limit;
            } else {
                v.vz = sign * limit;
            }
            sp = limit;
        }
        if f == 0 && !on_down && sp < CART_STOP_Q8 {
            v.vx = 0;
            v.vz = 0;
        }
    }
    let cx = bx * BLOCK + BLOCK / 2;
    let cz = bz * BLOCK + BLOCK / 2;
    if v.vx != 0 || v.vz != 0 {
        let dir = if v.vx > 0 {
            1u8
        } else if v.vx < 0 {
            3u8
        } else if v.vz > 0 {
            0u8
        } else {
            2u8
        };
        let passed = match dir {
            1 => v.x >= cx,
            3 => v.x <= cx,
            0 => v.z >= cz,
            _ => v.z <= cz,
        };
        if passed && rail_connect(world, dim, bx, by, bz, b, dir).is_none() {
            let p1 = (dir + 1) & 3;
            let p2 = (dir + 3) & 3;
            let mut chosen = 0xFFu8;
            let mut best_dot = i32::MIN;
            for d in [p1, p2] {
                if rail_connect(world, dim, bx, by, bz, b, d).is_some() {
                    let dot = ix * bstate::FDX[d as usize] + iz * bstate::FDZ[d as usize];
                    if dot > best_dot {
                        best_dot = dot;
                        chosen = d;
                    }
                }
            }
            if chosen != 0xFF {
                let speed = if v.vx != 0 {
                    v.vx.abs().max(16)
                } else {
                    v.vz.abs().max(16)
                };
                v.x = cx;
                v.z = cz;
                v.vx = 0;
                v.vz = 0;
                match chosen {
                    0 => v.vz = speed,
                    1 => v.vx = speed,
                    2 => v.vz = -speed,
                    _ => v.vx = -speed,
                }
                let target = yaw_for_dir(
                    bstate::FDX[chosen as usize],
                    bstate::FDZ[chosen as usize],
                );
                v.yaw = target;
                if ridden {
                    v.turn_target = target;
                    v.turning = true;
                }
            } else {
                v.vx = 0;
                v.vz = 0;
            }
        }
    }
    if v.vx != 0 || v.vz != 0 {
        let dir = if v.vx > 0 {
            1u8
        } else if v.vx < 0 {
            3u8
        } else if v.vz > 0 {
            0u8
        } else {
            2u8
        };
        let mut nx = v.x;
        let mut nz = v.z;
        if v.vx != 0 {
            nx += v.vx >> 8;
        } else {
            nz += v.vz >> 8;
        }
        let nbx = world_to_block_x(nx);
        let nbz = world_to_block_z(nz);
        if nbx != bx || nbz != bz {
            if let Some((tx, ty, tz)) = rail_connect(world, dim, bx, by, bz, b, dir) {
                if tx == nbx && tz == nbz {
                    v.x = nx;
                    v.z = nz;
                    bx = tx;
                    by = ty;
                    bz = tz;
                    b = world.get(dim, bx, by, bz);
                    let ccx = bx * BLOCK + BLOCK / 2;
                    let ccz = bz * BLOCK + BLOCK / 2;
                    if v.vx != 0 {
                        v.z = ccz;
                    } else {
                        v.x = ccx;
                    }
                    v.y = rail_surface_y(b, bx, by, bz, v.x, v.z);
                } else {
                    v.vx = 0;
                    v.vz = 0;
                    v.x = cx;
                    v.z = cz;
                }
            } else {
                v.vx = 0;
                v.vz = 0;
                v.x = cx;
                v.z = cz;
            }
        } else {
            v.x = nx;
            v.z = nz;
            if v.vx != 0 {
                v.z = cz;
            } else {
                v.x = cx;
            }
            v.y = rail_surface_y(b, bx, by, bz, v.x, v.z);
        }
        if v.vx != 0 || v.vz != 0 {
            if v.vx != 0 {
                v.yaw = yaw_for_dir(axis_sign(v.vx), 0);
            } else {
                v.yaw = yaw_for_dir(0, axis_sign(v.vz));
            }
        }
    }
}

/// Advance all vehicles one sim tick. Ridden one carries the player.
pub fn tick(
    world: &World,
    save: &mut WorldSave,
    riding: &mut i8,
    forward: i32,
    strafe: i32,
) {
    let dim = world.dim;
    let n = save.vehicles.len();
    for i in 0..n {
        let mut v = save.vehicles[i];
        if v.dim != dim {
            continue;
        }
        let ridden = *riding == i as i8;
        if v.kind == KIND_BOAT {
            step_boat(&mut v, world, &mut save.player, ridden, forward, strafe, dim);
        } else {
            step_cart(&mut v, world, &mut save.player, ridden, forward, strafe, dim);
        }
        save.vehicles[i] = v;
        if ridden {
            let p = &mut save.player;
            p.x = v.x;
            p.y = v.y + if v.kind == KIND_BOAT { 14 } else { 10 };
            p.z = v.z;
            p.vy = 0;
            p.on_ground = true;
        }
    }
}

pub fn encode_tail(vehicles: &[Vehicle], out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let mut n = 0u8;
    let mut at = 1usize;
    for v in vehicles.iter().take(MAX_VEH) {
        if at + REC_BYTES > out.len() {
            break;
        }
        out[at] = v.dim;
        out[at + 1] = v.kind;
        let yaw = (v.yaw & 0x0FFF).to_le_bytes();
        out[at + 2] = yaw[0];
        out[at + 3] = yaw[1];
        out[at + 4..at + 8].copy_from_slice(&v.x.to_le_bytes());
        out[at + 8..at + 12].copy_from_slice(&v.y.to_le_bytes());
        out[at + 12..at + 16].copy_from_slice(&v.z.to_le_bytes());
        at += REC_BYTES;
        n += 1;
    }
    out[0] = n;
    at
}

pub fn decode_tail(src: &[u8]) -> Vec<Vehicle> {
    let mut out = Vec::new();
    if src.is_empty() {
        return out;
    }
    let count = (src[0] as usize).min(MAX_VEH);
    let mut at = 1usize;
    for _ in 0..count {
        if at + REC_BYTES > src.len() {
            break;
        }
        let dim = src[at];
        let kind = src[at + 1];
        let yaw = u16::from_le_bytes([src[at + 2], src[at + 3]]) & 0x0FFF;
        let x = i32::from_le_bytes([src[at + 4], src[at + 5], src[at + 6], src[at + 7]]);
        let y = i32::from_le_bytes([src[at + 8], src[at + 9], src[at + 10], src[at + 11]]);
        let z = i32::from_le_bytes([src[at + 12], src[at + 13], src[at + 14], src[at + 15]]);
        if dim <= crate::world::DIM_VOID && kind <= KIND_CART {
            out.push(Vehicle::new(dim, kind, x, y, z, yaw));
        }
        at += REC_BYTES;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::WorldSave;
    use crate::world::DIM_OVERWORLD;
    use crate::{bstate, edits::Edits, STONE, AIR, WATER};

    fn test_world() -> (World, WorldSave) {
        let mut w = World::new(0, DIM_OVERWORLD);
        let edits = Edits::new();
        w.ensure_chunk(0, 0, &edits);
        // Build above the generated terrain so the test is deterministic.
        for z in 0..=8 {
            for x in -2..=6 {
                w.set(0, x, 40, z, AIR);
                w.set(0, x, 39, z, STONE);
            }
        }
        let save = WorldSave::new(Player::new_at(32, 41 * BLOCK, 32), 0, 0, 0);
        (w, save)
    }

    #[test]
    fn rail_auto_shape_and_surface_interpolation() {
        let (mut w, _) = test_world();
        // High NS rail at (0,41,2), step at (0,40,1): the lower rail slopes +Z.
        w.set(0, 0, 40, 2, STONE);
        w.set(0, 0, 41, 2, bstate::rail(1));
        assert_eq!(rail_desired_state(&w, 0, 0, 40, 1, 0), 3);
        let sl = bstate::rail(3);
        assert_eq!(rail_surface_y(sl, 0, 40, 1, 32, 96), 40 * BLOCK + 32);
        // An isolated flat rail defaults to legacy state 0; a straight X run
        // orients EW (state 2), and Z run orients NS (state 1).
        w.set(0, 1, 40, 4, bstate::rail(0));
        assert_eq!(rail_desired_state(&w, 0, 0, 40, 4, 0), 2, "EW line");
        // A step up with an NS high rail accepts the +Z slope port, but a
        // perpendicular slope does not connect to an NS high rail.
        assert_eq!(
            rail_connect(&w, 0, 0, 40, 1, sl, 0),
            Some((0, 41, 2)),
            "slope high port meets the NS high rail"
        );
        assert!(rail_connect(&w, 0, 0, 40, 1, sl, 1).is_none());
    }

    #[test]
    fn cart_rolls_down_a_slope_onto_flat_track() {
        let (mut w, mut save) = test_world();
        // Flat low rail z=0, slope +Z z=1, low at z=1/high at z=2; a flat
        // rail at the top is not needed for gravity rolling downhill.
        w.set(0, 0, 40, 0, bstate::rail(1));
        w.set(0, 0, 40, 1, bstate::rail(3));
        w.set(0, 0, 40, 2, STONE);
        let b = w.get(0, 0, 40, 1);
        let wx = 32;
        let wz = 1 * BLOCK + BLOCK / 2;
        let y = rail_surface_y(b, 0, 40, 1, wx, wz);
        save.vehicles.push(Vehicle::new(0, KIND_CART, wx, y, wz, 0));
        let mut riding = -1i8;
        for _ in 0..180 {
            tick(&w, &mut save, &mut riding, 0, 0);
        }
        let v = &save.vehicles[0];
        assert_eq!(crate::world_to_block_z(v.z), 0, "cart settled on low rail cell");
        assert!(v.z >= 0 && v.z <= BLOCK, "stopped inside the low rail cell: {}", v.z);
        assert_eq!(v.y, 40 * BLOCK);
    }

    #[test]
    fn cart_coasts_and_keeps_momentum() {
        let (mut w, mut save) = test_world();
        for z in 0..=20 {
            w.set(0, 0, 40, z, bstate::rail(1));
        }
        let mut cart = Vehicle::new(0, KIND_CART, 32, 40 * BLOCK, 32, 0);
        cart.vz = CART_MAX_Q8;
        save.vehicles.push(cart);
        let mut riding = -1i8;
        for _ in 0..60 {
            tick(&w, &mut save, &mut riding, 0, 0);
        }
        let v = &save.vehicles[0];
        assert!(
            v.vz > CART_MAX_Q8 / 4,
            "cart kept coasting momentum: {}",
            v.vz
        );
        // A slow unpowered cart settles instead of creeping forever.
        let mut slow = Vehicle::new(0, KIND_CART, 32, 40 * BLOCK, 32, 0);
        slow.vz = 64;
        save.vehicles[0] = slow;
        for _ in 0..120 {
            tick(&w, &mut save, &mut riding, 0, 0);
        }
        assert_eq!(save.vehicles[0].vz, 0);
        assert_eq!(save.vehicles[0].vx, 0);
    }

    #[test]
    fn boat_floats_and_drives_on_water() {
        let (mut w, mut save) = test_world();
        for z in 0..=6 {
            for x in -1..=5 {
                w.set(0, x, 40, z, WATER);
            }
        }
        let i = spawn_boat_at(&mut save, &w, 0, 40, 1, 0).unwrap();
        assert_eq!(save.vehicles[i].y, 41 * BLOCK - 8);
        let mut riding = -1i8;
        mount(&save.vehicles, i, &mut save.player, &mut riding);
        assert_eq!(riding, i as i8);
        let z0 = save.vehicles[i].z;
        for _ in 0..30 {
            tick(&w, &mut save, &mut riding, 127, 0);
        }
        assert!(save.vehicles[i].z > z0, "boat moved +Z");
        assert_eq!(save.player.z, save.vehicles[i].z);
    }

    #[test]
    fn vehicle_tail_round_trips_through_v26_save() {
        let (_, mut save) = test_world();
        save.vehicles.push(Vehicle::new(0, KIND_BOAT, 10, 20, 30, 1024));
        save.vehicles.push(Vehicle::new(2, KIND_CART, -70, 80 * BLOCK, 90, 2048));
        let b = crate::save::serialize(&save);
        assert_eq!(u16::from_le_bytes([b[4], b[5]]), 26);
        let back = crate::save::deserialize(&b).unwrap();
        assert_eq!(back.vehicles.len(), 2);
        assert_eq!(back.vehicles[0].kind, KIND_BOAT);
        assert_eq!(back.vehicles[0].z, 30);
        assert_eq!(back.vehicles[1].dim, 2);
        assert_eq!(back.vehicles[1].x, -70);
        assert_eq!(back.vehicles[1].yaw, 2048);
    }
}
