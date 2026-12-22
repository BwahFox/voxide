//! Host compatibility layer for shared PS1 game modules.
//!
//! The shared modules (`mob.rs`, `sleep.rs`, `redstone.rs`, ...) call a small
//! set of `crate::` functions that on the PS1 reach the resident world and
//! sound/particle pools. On the PC port the live `World`/`WorldSave` are owned
//! by `Game`, so during a call into shared code we publish raw pointers to
//! them in thread-local storage and drain queued side effects (sounds,
//! particles, explosion requests) at safe points. Everything is single-threaded.

use crate::bstate;
use crate::save::WorldSave;
use crate::world::World;
use std::cell::{Cell, RefCell};
use std::ptr;

thread_local! {
    static CURRENT_WORLD: Cell<*mut World> = const { Cell::new(ptr::null_mut()) };
    static CURRENT_SAVE: Cell<*mut WorldSave> = const { Cell::new(ptr::null_mut()) };
    static SOUNDS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static PARTICLES: RefCell<Vec<ParticleSpawn>> = const { RefCell::new(Vec::new()) };
    static BLASTS: RefCell<Vec<BlastRequest>> = const { RefCell::new(Vec::new()) };
    static FIRE_LIVE: Cell<bool> = const { Cell::new(false) };
    static RAINING: Cell<bool> = const { Cell::new(false) };
    static DIRTY: Cell<bool> = const { Cell::new(false) };
}

pub struct CtxGuard {
    prev_world: *mut World,
    prev_save: *mut WorldSave,
}

impl Drop for CtxGuard {
    fn drop(&mut self) {
        CURRENT_WORLD.with(|c| c.set(self.prev_world));
        CURRENT_SAVE.with(|c| c.set(self.prev_save));
    }
}

/// Publish `world` and `save` for shared modules until the guard drops.
pub fn enter(world: &mut World, save: &mut WorldSave) -> CtxGuard {
    let prev_world = CURRENT_WORLD.with(|c| c.replace(world as *mut World));
    let prev_save = CURRENT_SAVE.with(|c| c.replace(save as *mut WorldSave));
    CtxGuard {
        prev_world,
        prev_save,
    }
}

pub fn with_world<R>(f: impl FnOnce(&mut World) -> R) -> R {
    CURRENT_WORLD.with(|c| {
        let p = c.get();
        assert!(!p.is_null(), "shared module called outside a world context");
        // SAFETY: single-threaded gameplay, pointer valid for the guard scope.
        f(unsafe { &mut *p })
    })
}

pub fn with_save<R>(f: impl FnOnce(&mut WorldSave) -> R) -> R {
    CURRENT_SAVE.with(|c| {
        let p = c.get();
        assert!(!p.is_null(), "shared module called outside a save context");
        // SAFETY: single-threaded gameplay, pointer valid for the guard scope.
        f(unsafe { &mut *p })
    })
}

pub fn current_dim() -> u8 {
    with_world(|w| w.dim)
}

pub fn get_block_i32(x: i32, y: i32, z: i32) -> u8 {
    with_world(|w| w.get(w.dim, x, y, z))
}

pub fn set_block_i32(x: i32, y: i32, z: i32, b: u8) {
    with_world(|w| w.set(w.dim, x, y, z, b));
}

/// Mark that the live world has changed since its last card save.
pub fn edit_room() -> usize {
    with_save(|s| s.edits.room())
}

pub fn note_dirty() {
    DIRTY.with(|d| d.set(true));
}

/// Take and clear the dirty flag set by shared-module edits or inventory moves.
pub fn take_dirty() -> bool {
    DIRTY.with(|d| d.replace(false))
}

pub fn record_edit(x: i32, y: i32, z: i32, b: u8) -> bool {
    note_dirty();
    let dim = current_dim();
    let old = with_save(|s| s.edits.get(dim, x, y, z));
    let ok = with_save(|s| s.edits.record(dim, x, y, z, b));
    if let Some(ob) = old {
        if bstate::is_sign(ob)
            && (!bstate::is_sign(b) || bstate::sign_slot(ob) != bstate::sign_slot(b))
        {
            with_save(|s| s.signs.free_slot(bstate::sign_slot(ob)));
        }
    }
    ok
}

/// Set a block and record the edit (shared modules use `set_block_i32` +
/// `record_edit` separately; convenience for host-side simulation).
pub fn put_block(x: i32, y: i32, z: i32, b: u8) -> bool {
    if y < 0 || y >= crate::terrain::CH {
        return false;
    }
    set_block_i32(x, y, z, b);
    record_edit(x, y, z, b)
}

#[inline]
pub fn is_small_block(b: u8) -> bool {
    crate::shape::is_shape(b)
}

/// Simple host block-light estimate for mob spawning: nearby torches, lava,
/// fire and lumistone within a small radius.
pub fn block_light(x: i32, y: i32, z: i32) -> i32 {
    with_world(|w| {
        let d = w.dim;
        let mut best = 0i32;
        for dy in -4..=4 {
            for dz in -4..=4 {
                for dx in -4..=4 {
                    let b = w.get(d, x + dx, y + dy, z + dz);
                    let k = crate::kind_of(b);
                    let l = if k == crate::TORCH || k == crate::RSTORCH {
                        14
                    } else if crate::is_lava(b)
                        || k == crate::FIRE
                        || k == crate::LUMISTONE
                        || k == crate::JUKEBOX
                    {
                        15
                    } else {
                        0
                    };
                    if l > 0 {
                        best = best.max(l - dx.abs() - dy.abs() - dz.abs());
                    }
                }
            }
        }
        // Torches can reach a little farther than the small cube.
        for dy in -10i32..=10i32 {
            for dz in -10i32..=10i32 {
                for dx in -10i32..=10i32 {
                    if dx.abs() + dy.abs() + dz.abs() > 14 {
                        continue;
                    }
                    let b = w.get(d, x + dx, y + dy, z + dz);
                    if crate::kind_of(b) == crate::TORCH {
                        best = best.max(14 - dx.abs() - dy.abs() - dz.abs());
                    }
                }
            }
        }
        best.max(0)
    })
}

pub fn aabb_collides_dims(cx: i32, feet: i32, cz: i32, halfw: i32, height: i32) -> bool {
    with_world(|w| w.aabb_collides_dims(cx, feet, cz, halfw, height))
}

#[derive(Copy, Clone, Debug)]
pub struct ParticleSpawn {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub col: (u8, u8, u8),
    pub n: u32,
    pub seed: u32,
    pub spread: i32,
}

pub fn spawn_particles(
    wx: i32,
    wy: i32,
    wz: i32,
    col: (u8, u8, u8),
    n: u32,
    seed: u32,
    spread: i32,
) {
    PARTICLES.with(|q| {
        let mut q = q.borrow_mut();
        if q.len() < 128 {
            q.push(ParticleSpawn {
                x: wx,
                y: wy,
                z: wz,
                col,
                n,
                seed,
                spread,
            });
        }
    });
}

pub fn take_particles() -> Vec<ParticleSpawn> {
    PARTICLES.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

#[derive(Copy, Clone, Debug)]
pub struct BlastRequest {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub power: i32,
    pub seed: u32,
}

pub fn request_explosion(x: i32, y: i32, z: i32, power: i32, seed: u32) -> bool {
    BLASTS.with(|q| {
        let mut q = q.borrow_mut();
        if q.len() >= 8 {
            return false;
        }
        q.push(BlastRequest {
            x,
            y,
            z,
            power,
            seed,
        });
        true
    })
}

pub fn take_blasts() -> Vec<BlastRequest> {
    BLASTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

pub fn clear_queues() {
    SOUNDS.with(|q| q.borrow_mut().clear());
    PARTICLES.with(|q| q.borrow_mut().clear());
    BLASTS.with(|q| q.borrow_mut().clear());
}

pub fn set_fire_live(on: bool) {
    FIRE_LIVE.with(|c| c.set(on));
}

pub fn ignite_tnt(x: i32, y: i32, z: i32) {
    crate::tnt::prime(x, y, z, crate::tnt::FUSE_FULL);
}

pub fn fire_live() -> bool {
    FIRE_LIVE.with(|c| c.get())
}

pub fn set_raining(on: bool) {
    RAINING.with(|c| c.set(on));
}

pub fn is_raining() -> bool {
    RAINING.with(|c| c.get())
}

pub mod sfx {
    use super::*;

    fn push(idx: usize) {
        SOUNDS.with(|q| {
            let mut q = q.borrow_mut();
            if q.len() < 64 {
                q.push(idx);
            }
        });
    }

    pub fn pig(_d: i32) { push(14); }
    pub fn cow(_d: i32) { push(15); }
    pub fn sheep(_d: i32) { push(16); }
    pub fn chicken(_d: i32) { push(17); }
    pub fn zombie(_d: i32) { push(18); }
    pub fn skeleton(_d: i32) { push(18); }
    pub fn wolf(_d: i32) { push(20); }
    pub fn spider(_d: i32) { push(21); }
    pub fn sapper_hiss() { push(21); }
    pub fn arrow_hit(_d: i32) { push(26); }
    pub fn explode() { push(24); }
    pub fn thunder(_pct: u32, _pan: i32) { push(24); }
    pub fn bolt_impact(_d: i32, _pct: u32, _pan: i32) { push(24); }
    pub fn rain(_level: i32, _above: bool) {}
    pub fn hurt() { push(9); }
    pub fn place() { push(8); }
    pub fn break_block() { push(7); }
    pub fn door(_open: bool) { push(10); }
    pub fn chest_open() { push(11); }
    pub fn lever(_on: bool) { push(12); }
    pub fn piston(_out: bool) { push(12); }
    pub fn bow_shoot(_power: i32) { push(25); }
    pub fn hit_mob() { push(9); }
    pub fn splash() { push(22); }
    pub fn eat() { push(23); }
    pub fn blip() { push(12); }
    pub fn confirm() { push(13); }
}

pub fn take_sounds() -> Vec<usize> {
    SOUNDS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}
