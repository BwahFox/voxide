//! Host-side world simulation: blasts, fire, fluids, redstone, crops/saplings,
//! weather, particles and item drops. Uses the shared PS1 rule modules where
//! possible (`blast`, `flame`, `redstone`, `tnt`, `mob`, `sleep`, `bow`) through
//! the `shim` active-world facade.

use crate::shim;
use crate::save::{Player, WorldSave};
use crate::world::{self, World};
use crate::terrain::CH;
use crate::{blocks, blast, flame, kind_of, redstone, tnt, BLOCK};
use std::collections::VecDeque;

#[derive(Copy, Clone)]
pub struct Crop {
    pub dim: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub stage: u16,
}

#[derive(Copy, Clone)]
pub struct Sapling {
    pub dim: u8,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub stage: u16,
}

#[derive(Copy, Clone)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub life: u16,
    pub col: (u8, u8, u8),
}

#[derive(Copy, Clone)]
pub struct Drop {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub vx: i32,
    pub vy: i32,
    pub vz: i32,
    pub item: u8,
    pub count: u16,
    pub durability: u16,
    pub age: u16,
    pub delay: u16,
}

impl Drop {
    pub fn render_pos(&self) -> (f32, f32, f32) {
        (
            self.x as f32 / (BLOCK as f32 * 256.0),
            self.y as f32 / (BLOCK as f32 * 256.0),
            self.z as f32 / (BLOCK as f32 * 256.0),
        )
    }
}

#[derive(Copy, Clone)]
struct FireCell {
    x: i32,
    y: i32,
    z: i32,
    age: u8,
    due: u16,
}

#[derive(Copy, Clone, Default)]
pub struct WeatherState {
    pub raining: bool,
    pub thundering: bool,
    pub rain_t: u32,
    pub thunder_t: u32,
    pub clear_t: u32,
    pub rain_q: u32,
    pub thunder_q: u32,
    pub flash: u8,
    pub sub: u8,
}

pub struct Sim {
    pub redstone: redstone::Net,
    fluid_q: VecDeque<(i32, i32, i32)>,
    fluid_phase: u32,
    fire: Vec<FireCell>,
    fire_rng: u32,
    pub crops: Vec<Crop>,
    pub saplings: Vec<Sapling>,
    pub particles: Vec<Particle>,
    pub drops: Vec<Drop>,
    pub weather: WeatherState,
    pub portal_dwell: u16,
    pub portal_immune: u16,
    pub kick: [i32; 3],
    rng: u32,
    sim_tick: u32,
    grass_cursor: u32,
}

const FLUID_BUDGET: usize = 6;
const FLUID_Q: usize = 256;
const FIRE_CAP: usize = 48;
const FIRE_PER_TICK: usize = 2;
const RANDOM_TICK_ODDS: u32 = 4096;
const RAMP: u32 = crate::units::java_ticks(100) as u32;
const MAX_PARTICLES: usize = 96;
const MAX_DROPS: usize = 64;

impl Sim {
    pub fn new() -> Self {
        Self {
            redstone: redstone::Net::new(),
            fluid_q: VecDeque::new(),
            fluid_phase: 0,
            fire: Vec::new(),
            fire_rng: 0x2545_F491,
            crops: Vec::new(),
            saplings: Vec::new(),
            particles: Vec::new(),
            drops: Vec::new(),
            weather: WeatherState::default(),
            portal_dwell: 0,
            portal_immune: 0,
            kick: [0; 3],
            rng: 0x1234_5679,
            sim_tick: 0,
            grass_cursor: 0,
        }
    }

    pub fn reset(&mut self) {
        self.redstone.clear();
        self.fluid_q.clear();
        self.fluid_phase = 0;
        self.fire.clear();
        self.fire_rng = 0x2545_F491;
        self.crops.clear();
        self.saplings.clear();
        self.particles.clear();
        self.drops.clear();
        self.weather = WeatherState::default();
        self.portal_dwell = 0;
        self.portal_immune = 0;
        self.kick = [0; 3];
        self.rng = 0x1234_5679;
        self.sim_tick = 0;
        self.grass_cursor = 0;
        shim::set_fire_live(false);
        shim::set_raining(false);
    }

    fn rand(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x >> 4
    }

    pub fn note_block(&mut self, x: i32, y: i32, z: i32, b: u8) {
        self.redstone.changed(x, y, z, b);
    }

    pub fn regrow_from_edits(&mut self, save: &WorldSave) {
        self.crops.clear();
        self.saplings.clear();
        save.edits.for_each(|d, x, y, z, b| {
            if b == crate::WHEAT && self.crops.len() < 64 {
                self.crops.push(Crop { dim: d, x, y, z, stage: 1 });
            } else if b == crate::SAPLING && self.saplings.len() < 32 {
                self.saplings.push(Sapling { dim: d, x, y, z, stage: 1 });
            }
        });
    }

    pub fn note_load_edits(&mut self, save: &WorldSave) {
        save.edits.for_each(|_d, x, y, z, b| {
            self.redstone.changed(x, y, z, b);
        });
    }

    // ---- Weather ----------------------------------------------------------

    fn weather_roll(&mut self, lo: i32, hi: i32) -> u32 {
        let span = (hi - lo + 1).max(1) as u32;
        crate::units::java_ticks(lo + (self.rand() % span) as i32) as u32
    }

    pub fn weather_tick(&mut self) {
        let mut w = self.weather;
        if w.clear_t > 0 {
            w.clear_t -= 1;
            w.rain_t = if w.raining { 0 } else { 1 };
            w.thunder_t = if w.thundering { 0 } else { 1 };
            w.raining = false;
            w.thundering = false;
        } else {
            if w.rain_t > 0 {
                w.rain_t -= 1;
                if w.rain_t == 0 {
                    w.raining = !w.raining;
                }
            } else {
                let next = if w.raining {
                    self.weather_roll(12_000, 24_000)
                } else {
                    self.weather_roll(12_000, 180_000)
                };
                w.rain_t = next;
            }
            if w.thunder_t > 0 {
                w.thunder_t -= 1;
                if w.thunder_t == 0 {
                    w.thundering = !w.thundering;
                }
            } else {
                let next = if w.thundering {
                    self.weather_roll(3_600, 15_600)
                } else {
                    self.weather_roll(12_000, 180_000)
                };
                w.thunder_t = next;
            }
        }
        if w.raining {
            w.rain_q = (w.rain_q + 1).min(RAMP);
        } else {
            w.rain_q = w.rain_q.saturating_sub(1);
        }
        if w.thundering {
            w.thunder_q = (w.thunder_q + 1).min(RAMP);
        } else {
            w.thunder_q = w.thunder_q.saturating_sub(1);
        }
        self.weather = w;
        let raining = self.raining();
        shim::set_raining(raining);
        crate::mob::set_raining(raining);
    }

    pub fn rain(&self) -> i32 {
        (self.weather.rain_q * 255 / RAMP) as i32
    }
    pub fn thunder(&self) -> i32 {
        (self.weather.thunder_q * self.weather.rain_q * 255 / (RAMP * RAMP)) as i32
    }
    pub fn raining(&self) -> bool {
        self.weather.rain_q * 5 > RAMP
    }
    pub fn thundering(&self) -> bool {
        self.weather.thunder_q * self.weather.rain_q * 10 > 9 * RAMP * RAMP
    }
    pub fn flash(&self) -> i32 {
        self.weather.flash as i32 * 128
    }
    pub fn flashing(&self) -> bool {
        self.weather.flash > 0
    }
    pub fn sleep_clear(&mut self) {
        self.weather.raining = false;
        self.weather.rain_t = 0;
        self.weather.thundering = false;
        self.weather.thunder_t = 0;
        shim::set_raining(false);
    }
    pub fn weather_command(&mut self, kind: u8) {
        let (clear, t, rain, thunder) = match kind {
            0 => (self.weather_roll(12_000, 180_000), 0, false, false),
            1 => (0, self.weather_roll(12_000, 24_000), true, false),
            _ => (0, self.weather_roll(3_600, 15_600), true, true),
        };
        self.weather.clear_t = clear;
        self.weather.rain_t = t;
        self.weather.thunder_t = t;
        self.weather.raining = rain;
        self.weather.thundering = thunder;
    }
    pub fn weather_saved(&self) -> (u8, u32, u32, u32) {
        (
            (self.weather.raining as u8) | ((self.weather.thundering as u8) << 1),
            self.weather.rain_t,
            self.weather.thunder_t,
            self.weather.clear_t,
        )
    }
    pub fn weather_restore(&mut self, flags: u8, rain_t: u32, thunder_t: u32, clear_t: u32) {
        self.weather = WeatherState::default();
        let cap = crate::units::java_ticks(180_000) as u32;
        self.weather.raining = flags & 1 != 0;
        self.weather.thundering = flags & 2 != 0;
        self.weather.rain_t = rain_t.min(cap);
        self.weather.thunder_t = thunder_t.min(cap);
        self.weather.clear_t = clear_t.min(cap);
        if self.weather.raining {
            self.weather.rain_q = RAMP;
            if self.weather.thundering {
                self.weather.thunder_q = RAMP;
            }
        }
        let raining = self.raining();
        shim::set_raining(raining);
        crate::mob::set_raining(raining);
    }

    /// One sim tick of weather + lightning. Returns player hazard damage.
    fn tick_weather(&mut self, px: i32, pz: i32) -> i32 {
        self.weather_tick();
        let mut dmg = 0;
        if self.weather.flash > 0 {
            self.weather.flash -= 1;
        }
        self.weather.sub = (self.weather.sub + 1) % 3;
        if self.thundering() && self.weather.sub == 0 {
            // 1 in 100,000 per ticked chunk around the player: with the loaded
            // 5x5 ring this is a rare strike, as in Java.
            let r = self.rand();
            if r % 100_000 == 0 {
                let ox = ((self.rand() % 129) as i32 - 64) * BLOCK;
                let oz = ((self.rand() % 129) as i32 - 64) * BLOCK;
                let bx = crate::world_to_block_x(px + ox);
                let bz = crate::world_to_block_z(pz + oz);
                let sy = world::surface_y(bx, bz);
                self.weather.flash = 2;
                shim::sfx::thunder(80, 0);
                if ox.abs() < 3 * BLOCK && oz.abs() < 3 * BLOCK {
                    dmg = 5;
                }
                if sy > 1 && sy < CH {
                    let below = shim::get_block_i32(bx, sy - 1, bz);
                    let here = shim::get_block_i32(bx, sy, bz);
                    if here == crate::AIR
                        && below != crate::AIR
                        && !crate::is_water(below)
                        && !crate::is_lava(below)
                        && !blocks::is_cross_plant(below)
                    {
                        self.light_fire_at(bx, sy, bz);
                    }
                }
            }
        }
        dmg
    }

    // ---- Fluids -----------------------------------------------------------

    pub fn wake_fluid(&mut self, x: i32, y: i32, z: i32) {
        let b = shim::get_block_i32(x, y, z);
        if crate::is_lava(b) {
            self.try_ignite(x + 1, y, z);
            self.try_ignite(x - 1, y, z);
            self.try_ignite(x, y + 1, z);
            self.try_ignite(x, y - 1, z);
            self.try_ignite(x, y, z + 1);
            self.try_ignite(x, y, z - 1);
        } else if self.is_flammable(b) {
            self.try_ignite(x, y, z);
        }
        for (dx, dy, dz) in [(0, 0, 0), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
            if self.fluid_q.len() < FLUID_Q {
                self.fluid_q.push_back((x + dx, y + dy, z + dz));
            }
        }
    }

    fn fluid_replaceable(b: u8) -> bool {
        b == crate::AIR || blocks::is_cross_plant(b)
    }

    fn lowest_level(get: impl Fn(i32, i32, i32) -> u8, x: i32, y: i32, z: i32, lava: bool) -> u8 {
        let max = if lava { crate::LAVA_MAX_RUN } else { crate::WATER_MAX_RUN };
        let mut best = max + 1;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let b = get(x + dx, y, z + dz);
            let l = if lava { crate::lava_level(b) } else { crate::water_level(b) };
            if l < best {
                best = l;
            }
        }
        best
    }

    fn fluid_put(&mut self, x: i32, y: i32, z: i32, b: u8) {
        if shim::get_block_i32(x, y, z) == b {
            return;
        }
        shim::put_block(x, y, z, b);
        self.wake_fluid(x, y, z);
    }

    fn water_step(&mut self, x: i32, y: i32, z: i32, level: u8) {
        let get = |x: i32, y: i32, z: i32| shim::get_block_i32(x, y, z);
        if level > 0 {
            let mut src = 0;
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if get(x + dx, y, z + dz) == crate::WATER {
                    src += 1;
                }
            }
            if src >= 2 && !Self::fluid_replaceable(get(x, y - 1, z)) {
                self.fluid_put(x, y, z, crate::WATER);
                return;
            }
            let fed = crate::is_water(get(x, y + 1, z))
                || Self::lowest_level(get, x, y, z, false) < level;
            if !fed {
                self.fluid_put(x, y, z, crate::AIR);
                return;
            }
        }
        let below = get(x, y - 1, z);
        if Self::fluid_replaceable(below) {
            self.fluid_put(x, y - 1, z, crate::water_of_level(1));
            return;
        }
        if crate::is_lava(below) {
            let made = if below == crate::LAVA { crate::OBSIDIAN } else { crate::COBBLE };
            self.fluid_put(x, y - 1, z, made);
            return;
        }
        if crate::is_water(below) {
            return;
        }
        let next = level + 1;
        if next > crate::WATER_MAX_RUN {
            return;
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, nz) = (x + dx, z + dz);
            let nb = get(nx, y, nz);
            if crate::is_lava(nb) {
                let made = if nb == crate::LAVA { crate::OBSIDIAN } else { crate::COBBLE };
                self.fluid_put(nx, y, nz, made);
            } else {
                let nl = crate::water_level(nb);
                if Self::fluid_replaceable(nb) || (nl <= crate::WATER_MAX_RUN && nl > next) {
                    self.fluid_put(nx, y, nz, crate::water_of_level(next));
                }
            }
        }
    }

    fn lava_step(&mut self, x: i32, y: i32, z: i32, level: u8) {
        let get = |x: i32, y: i32, z: i32| shim::get_block_i32(x, y, z);
        if level > 0 {
            let fed = crate::is_lava(get(x, y + 1, z))
                || Self::lowest_level(get, x, y, z, true) < level;
            if !fed {
                self.fluid_put(x, y, z, crate::AIR);
                return;
            }
        }
        let below = get(x, y - 1, z);
        if Self::fluid_replaceable(below) {
            self.fluid_put(x, y - 1, z, crate::lava_of_level(1));
            return;
        }
        if crate::is_water(below) {
            self.fluid_put(x, y - 1, z, crate::STONE);
            return;
        }
        if crate::is_lava(below) {
            return;
        }
        let next = level + 1;
        if next > crate::LAVA_MAX_RUN {
            return;
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, nz) = (x + dx, z + dz);
            let nb = get(nx, y, nz);
            if crate::is_water(nb) {
                self.fluid_put(nx, y, nz, crate::COBBLE);
            } else {
                let nl = crate::lava_level(nb);
                if Self::fluid_replaceable(nb) || (nl <= crate::LAVA_MAX_RUN && nl > next) {
                    self.fluid_put(nx, y, nz, crate::lava_of_level(next));
                }
            }
        }
    }

    fn fluid_tick(&mut self) {
        let lava_every = if world::dimension() == world::DIM_INFERNO { 2 } else { 6 };
        let lava_turn = self.fluid_phase % lava_every == 0;
        self.fluid_phase = self.fluid_phase.wrapping_add(1);
        let mut n = 0;
        let mut deferred = 0;
        while n < FLUID_BUDGET {
            let Some((x, y, z)) = self.fluid_q.pop_front() else { break };
            if y <= 0 || y >= CH {
                continue;
            }
            let b = shim::get_block_i32(x, y, z);
            if !lava_turn && crate::is_lava(b) {
                if self.fluid_q.len() < FLUID_Q {
                    self.fluid_q.push_back((x, y, z));
                }
                deferred += 1;
                if deferred > FLUID_BUDGET * 2 {
                    break;
                }
                continue;
            }
            if crate::is_water(b) {
                let l = crate::water_level(b);
                self.water_step(x, y, z, l);
            } else if crate::is_lava(b) {
                let l = crate::lava_level(b);
                self.lava_step(x, y, z, l);
            }
            self.try_ignite(x, y, z);
            n += 1;
        }
    }

    // ---- Fire -------------------------------------------------------------

    fn is_flammable(&self, b: u8) -> bool {
        fire_odds(b).1 > 0
    }

    pub fn light_fire_at(&mut self, x: i32, y: i32, z: i32) -> bool {
        let here = shim::get_block_i32(x, y, z);
        if y < 1
            || y >= CH
            || !(here == crate::AIR
                || here == crate::TALL_GRASS
                || here == crate::FLOWER_R
                || here == crate::FLOWER_Y)
        {
            return false;
        }
        if !self.fire_can_survive(x, y, z) {
            return false;
        }
        self.kindle(x, y, z, 0)
    }

    fn fire_can_survive(&self, x: i32, y: i32, z: i32) -> bool {
        let below = fire_cell(shim::get_block_i32(x, y - 1, z));
        if below.sturdy {
            return true;
        }
        for (dx, dy, dz) in crate::DIRS {
            if fire_odds(shim::get_block_i32(x + dx, y + dy, z + dz)).1 > 0 {
                return true;
            }
        }
        false
    }

    fn kindle(&mut self, x: i32, y: i32, z: i32, age: u8) -> bool {
        if self.fire.len() >= FIRE_CAP {
            return false;
        }
        if shim::get_block_i32(x, y, z) != crate::FIRE {
            shim::set_block_i32(x, y, z, crate::FIRE);
        }
        let due = self.fire_delay();
        self.fire.push(FireCell { x, y, z, age, due });
        shim::set_fire_live(true);
        true
    }

    fn fire_delay(&mut self) -> u16 {
        let d = flame::tick_delay(self.rand() % 10);
        crate::units::java_ticks(d as i32) as u16
    }

    fn try_ignite(&mut self, x: i32, y: i32, z: i32) {
        let b = shim::get_block_i32(x, y, z);
        if !self.is_flammable(b) {
            return;
        }
        let lava = crate::is_lava(shim::get_block_i32(x + 1, y, z))
            || crate::is_lava(shim::get_block_i32(x - 1, y, z))
            || crate::is_lava(shim::get_block_i32(x, y, z + 1))
            || crate::is_lava(shim::get_block_i32(x, y, z - 1))
            || crate::is_lava(shim::get_block_i32(x, y + 1, z))
            || crate::is_lava(shim::get_block_i32(x, y - 1, z));
        if !lava {
            return;
        }
        if b == crate::TNT {
            let _ = tnt::prime(x, y, z, tnt::FUSE_FULL);
        } else if shim::get_block_i32(x, y + 1, z) == crate::AIR {
            self.light_fire_at(x, y + 1, z);
        }
    }

    fn fire_tick(&mut self) {
        if self.fire.is_empty() {
            shim::set_fire_live(false);
            return;
        }
        let mut ran = 0;
        let mut i = 0;
        let mut spawns: Vec<FireCell> = Vec::new();
        while i < self.fire.len() {
            if self.fire[i].due > 0 {
                self.fire[i].due -= 1;
                i += 1;
                continue;
            }
            if ran >= FIRE_PER_TICK {
                i += 1;
                continue;
            }
            ran += 1;
            let (x, y, z, age) = {
                let f = self.fire[i];
                (f.x, f.y, f.z, f.age)
            };
            if shim::get_block_i32(x, y, z) != crate::FIRE {
                self.fire.swap_remove(i);
                continue;
            }
            let raining = self.raining();
            let mut env = FireEnv {
                spawns: &mut spawns,
                rng: self.fire_rng,
                raining,
            };
            let res = flame::tick(&mut env, x, y, z, age);
            self.fire_rng = env.rng;
            match res {
                Some(a) => {
                    let due = crate::units::java_ticks(flame::tick_delay(self.rand() % 10) as i32) as u16;
                    if let Some(slot) = self.fire.iter_mut().find(|f| f.x == x && f.y == y && f.z == z) {
                        slot.age = a;
                        slot.due = due;
                    }
                }
                None => {
                    if let Some(pos) = self.fire.iter().position(|f| f.x == x && f.y == y && f.z == z) {
                        self.fire.swap_remove(pos);
                    }
                    if shim::get_block_i32(x, y, z) == crate::FIRE {
                        shim::set_block_i32(x, y, z, crate::AIR);
                    }
                }
            }
            i += 1;
        }
        for f in spawns {
            if self.fire.len() < FIRE_CAP {
                self.fire.push(f);
            }
        }
        if self.fire.is_empty() {
            shim::set_fire_live(false);
        }
    }

    // ---- Crops / saplings -------------------------------------------------

    pub fn plant_crop(&mut self, x: i32, y: i32, z: i32) {
        let dim = shim::current_dim();
        if self.crops.len() < 64 && !self.crops.iter().any(|c| c.x == x && c.y == y && c.z == z && c.dim == dim) {
            self.crops.push(Crop { dim, x, y, z, stage: 1 });
        }
    }

    pub fn plant_sapling(&mut self, x: i32, y: i32, z: i32) {
        let dim = shim::current_dim();
        if self.saplings.len() < 32 && !self.saplings.iter().any(|s| s.x == x && s.y == y && s.z == z && s.dim == dim) {
            self.saplings.push(Sapling { dim, x, y, z, stage: 1 });
        }
    }

    pub fn bone_meal(&mut self, x: i32, y: i32, z: i32) -> bool {
        let Some(i) = self.crops.iter().position(|c| c.x == x && c.y == y && c.z == z && c.dim == shim::current_dim()) else {
            return false;
        };
        let stage = self.crops[i].stage + 2 + (self.rand() % 4) as u16;
        if stage >= 8 {
            shim::put_block(x, y, z, crate::WHEAT_RIPE);
            self.crops.swap_remove(i);
        } else {
            self.crops[i].stage = stage;
        }
        true
    }

    fn crop_tick(&mut self) {
        let dim = shim::current_dim();
        let mut i = 0;
        while i < self.crops.len() {
            let c = self.crops[i];
            let loaded = world::column_loaded(c.x, c.z);
            if c.dim != dim || !loaded {
                i += 1;
                continue;
            }
            if shim::get_block_i32(c.x, c.y, c.z) != crate::WHEAT {
                self.crops.swap_remove(i);
                continue;
            }
            if self.rand() % RANDOM_TICK_ODDS == 0 {
                let stage = c.stage + 1;
                if stage >= 8 {
                    shim::put_block(c.x, c.y, c.z, crate::WHEAT_RIPE);
                    self.crops.swap_remove(i);
                    continue;
                }
                self.crops[i].stage = stage;
            }
            i += 1;
        }
    }

    fn sap_tick(&mut self) {
        let dim = shim::current_dim();
        let mut i = 0;
        while i < self.saplings.len() {
            let s = self.saplings[i];
            let loaded = world::column_loaded(s.x, s.z);
            if s.dim != dim || !loaded {
                i += 1;
                continue;
            }
            if shim::get_block_i32(s.x, s.y, s.z) != crate::SAPLING {
                self.saplings.swap_remove(i);
                continue;
            }
            if self.rand() % RANDOM_TICK_ODDS == 0 {
                let stage = s.stage + 1;
                if stage >= 3 {
                    if self.grow_tree(s.x, s.y, s.z) {
                        shim::sfx::place();
                        self.saplings.swap_remove(i);
                        continue;
                    }
                } else {
                    self.saplings[i].stage = stage;
                }
            }
            i += 1;
        }
    }

    fn grass_tick(&mut self, px: i32, pz: i32) {
        const GRASS_CELLS_PER_TICK: u32 = 114;
        const GRASS_SWEEP: u32 = 25 * 16384;
        let pcx = crate::floor_div(crate::world_to_block_x(px), 16);
        let pcz = crate::floor_div(crate::world_to_block_z(pz), 16);
        let mut done = 0u32;
        while done < GRASS_CELLS_PER_TICK {
            let pos = self.grass_cursor;
            self.grass_cursor = if pos + 1 >= GRASS_SWEEP { 0 } else { pos + 1 };
            done += 1;
            let slot = pos as usize / 16384;
            let idx = pos as usize % 16384;
            let cx = pcx + (slot % 5) as i32 - 2;
            let cz = pcz + (slot / 5) as i32 - 2;
            let lx = (idx & 15) as i32;
            let lz = ((idx >> 4) & 15) as i32;
            let ly = (idx >> 8) as i32;
            let wx = cx * 16 + lx;
            let wz = cz * 16 + lz;
            let cur = shim::get_block_i32(wx, ly, wz);
            if cur == crate::LEAVES {
                // Leaves far from any trunk slowly decay once their tree is gone.
                // Skip the loaded-chunk edge, where the trunk is only in an
                // unloaded neighbour; decaying there leaked AIR edits as the
                // streaming ring moved.
                if self.rand() % 20 == 0
                    && world::column_loaded(wx - 2, wz - 2)
                    && world::column_loaded(wx + 2, wz - 2)
                    && world::column_loaded(wx - 2, wz + 2)
                    && world::column_loaded(wx + 2, wz + 2)
                    && !self.has_wood_nearby(wx, ly, wz)
                {
                    if shim::record_edit(wx, ly, wz, crate::AIR) {
                        shim::set_block_i32(wx, ly, wz, crate::AIR);
                        // Decorating leaves drop a sapling 1 in 20 when they
                        // decay, like manually broken leaves (minecraft.wiki/w/Leaves).
                        if self.rand() % 20 == 0 {
                            let seed = self.rand();
                            self.spawn_drop(
                                wx * BLOCK + BLOCK / 2,
                                ly * BLOCK + BLOCK / 4,
                                wz * BLOCK + BLOCK / 2,
                                crate::SAPLING,
                                1,
                                seed,
                            );
                        }
                    }
                }
                continue;
            }
            if cur != crate::DIRT {
                continue;
            }
            let above = shim::get_block_i32(wx, ly + 1, wz);
            if above != crate::AIR && !blocks::is_cross_plant(above) {
                continue;
            }
            let mut near = false;
            'near: for dy in -1..=1 {
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        if (dx != 0 || dy != 0 || dz != 0)
                            && shim::get_block_i32(wx + dx, ly + dy, wz + dz) == crate::GRASS
                        {
                            near = true;
                            break 'near;
                        }
                    }
                }
            }
            if near && self.rand() % 20 < 5 {
                if shim::record_edit(wx, ly, wz, crate::GRASS) {
                    shim::set_block_i32(wx, ly, wz, crate::GRASS);
                }
            }
        }
    }

    fn has_wood_nearby(&self, wx: i32, wy: i32, wz: i32) -> bool {
        for dy in -5..=1 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    if shim::get_block_i32(wx + dx, wy + dy, wz + dz) == crate::WOOD {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn grow_tree(&mut self, wx: i32, wy: i32, wz: i32) -> bool {
        const TREE_EDIT_RESERVE: usize = 40;
        if shim::edit_room() < TREE_EDIT_RESERVE {
            return false;
        }
        let h = 4;
        for i in 0..h {
            if !shim::record_edit(wx, wy + i, wz, crate::WOOD) {
                return false;
            }
            shim::set_block_i32(wx, wy + i, wz, crate::WOOD);
        }
        for ly in (wy + h - 2)..(wy + h) {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if !(dx == 0 && dz == 0)
                        && shim::get_block_i32(wx + dx, ly, wz + dz) == crate::AIR
                    {
                        if !shim::record_edit(wx + dx, ly, wz + dz, crate::LEAVES) {
                            return false;
                        }
                        shim::set_block_i32(wx + dx, ly, wz + dz, crate::LEAVES);
                    }
                }
            }
        }
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            if shim::get_block_i32(wx + dx, wy + h, wz + dz) == crate::AIR {
                if !shim::record_edit(wx + dx, wy + h, wz + dz, crate::LEAVES) {
                    return false;
                }
                shim::set_block_i32(wx + dx, wy + h, wz + dz, crate::LEAVES);
            }
        }
        true
    }

    // ---- Redstone ---------------------------------------------------------

    fn apply_redstone_effects(fx: &[redstone::Effect]) {
        for e in fx {
            match *e {
                redstone::Effect::Door(x, y, z, open) => blocks::set_door(x, y, z, open),
                redstone::Effect::Piston(x, y, z, on) => blocks::drive_piston(x, y, z, on),
                redstone::Effect::Tnt(x, y, z) => shim::ignite_tnt(x, y, z),
            }
        }
    }

    fn redstone_tick(&mut self) {
        struct Cells;
        impl redstone::Cells for Cells {
            fn block(&self, x: i32, y: i32, z: i32) -> u8 {
                shim::get_block_i32(x, y, z)
            }
            fn conductor(&self, b: u8) -> bool {
                blocks::is_sturdy(b)
            }
            fn loaded(&self, x: i32, z: i32) -> bool {
                world::column_loaded(x, z)
            }
        }
        let mut fx = [redstone::Effect::Tnt(0, 0, 0); redstone::EFFECTS];
        let n = self.redstone.step(&Cells, &mut fx);
        Self::apply_redstone_effects(&fx[..n]);
    }

    pub fn lever_thrown(&mut self, x: i32, y: i32, z: i32) {
        struct Cells;
        impl redstone::Cells for Cells {
            fn block(&self, x: i32, y: i32, z: i32) -> u8 {
                shim::get_block_i32(x, y, z)
            }
            fn conductor(&self, b: u8) -> bool {
                blocks::is_sturdy(b)
            }
            fn loaded(&self, x: i32, z: i32) -> bool {
                world::column_loaded(x, z)
            }
        }
        let mut fx = [redstone::Effect::Tnt(0, 0, 0); redstone::EFFECTS];
        let n = self.redstone.react(&Cells, x, y, z, &mut fx, 0);
        self.redstone.mark_dirty();
        Self::apply_redstone_effects(&fx[..n]);
    }

    // ---- Blasts -----------------------------------------------------------

    pub fn apply_blast(&mut self, x: i32, y: i32, z: i32, power: i32, seed: u32) {
        let r = blast::REACH_CELLS;
        let side = blast::SIDE;
        let cx = crate::floor_div(x, BLOCK);
        let cy = crate::floor_div(y, BLOCK);
        let cz = crate::floor_div(z, BLOCK);
        let fx = (x - cx * BLOCK) << 10;
        let fy = (y - cy * BLOCK) << 10;
        let fz = (z - cz * BLOCK) << 10;
        let mut snap = [crate::AIR; blast::CELLS];
        let mut layers = 0u32;
        for dz in -r..=r {
            for dx in -r..=r {
                let col = ((dz + r) as usize * side) + (dx + r) as usize;
                let base = col * side;
                for dy in -r..=r {
                    let by = cy + dy;
                    let b = if by < 1 || by >= CH {
                        255
                    } else {
                        shim::get_block_i32(cx + dx, by, cz + dz)
                    };
                    snap[base + (dy + r) as usize] = b;
                }
                layers |= blast::column_layers(&snap[base..base + side]);
            }
        }
        let mut res = [blast::NO_BLOCK; 256];
        for b in 0..256usize {
            res[b] = if b == crate::AIR as usize {
                blast::NO_BLOCK
            } else if b == 255 {
                1_000_000
            } else {
                blast_resistance100(b as u8)
            };
        }
        let mut cube = blast::Cube::new();
        let steps = blast::max_steps(power);
        {
            let mut scene = blast::Scene {
                snap: &snap,
                res: &res,
                cube: &mut cube,
            };
            for k in 0..blast::RAYS {
                let d = &blast::RAY_DIRS[k as usize];
                if blast::band_is_air(layers, fy, d.sy as i32, steps) {
                    continue;
                }
                blast::trace(
                    &mut scene,
                    (fx, fy, fz),
                    (d.sx as i32, d.sy as i32, d.sz as i32),
                    blast::ray_power(power, seed, d.k as u32),
                );
            }
        }
        let room = shim::with_save(|s| s.edits.room());
        let log = room >= cube.count() as usize + 128;
        let mut n = 0u32;
        for col in 0..side * side {
            let mask = cube.column_mask(col);
            if mask == 0 {
                continue;
            }
            let dz = (col / side) as i32 - r;
            let dx = (col % side) as i32 - r;
            let mut m = mask;
            while m != 0 {
                let k = m.trailing_zeros() as usize;
                m &= m - 1;
                let yy = cy - r + k as i32;
                if yy < 1 || yy >= CH {
                    continue;
                }
                let (bx, bz) = (cx + dx, cz + dz);
                let b = shim::get_block_i32(bx, yy, bz);
                if b == crate::AIR {
                    continue;
                }
                n = n.wrapping_add(1);
                if b == crate::TNT {
                    if tnt::spawn(bx, yy, bz, crate::units::java_ticks(blast::chain_fuse_ticks(seed, n))) {
                        if log {
                            shim::put_block(bx, yy, bz, crate::AIR);
                        } else {
                            shim::set_block_i32(bx, yy, bz, crate::AIR);
                        }
                    }
                    continue;
                }
                if b == crate::CHEST || b == crate::FURNACE {
                    shim::with_save(|s| {
                        s.chests.retain(|c| !(c.dim == world::dimension() && c.x == bx && c.y == yy && c.z == bz));
                        s.furnaces.retain(|f| !(f.dim == world::dimension() && f.x == bx && f.y == yy && f.z == bz));
                    });
                }
                if blast::drops(seed, n, power) {
                    let item = blocks::drop_of(b);
                    if item != crate::AIR {
                        self.spawn_drop(
                            bx * BLOCK + BLOCK / 2,
                            yy * BLOCK + BLOCK / 4,
                            bz * BLOCK + BLOCK / 2,
                            item,
                            1,
                            seed ^ n,
                        );
                    }
                }
                if log {
                    shim::put_block(bx, yy, bz, crate::AIR);
                } else {
                    shim::set_block_i32(bx, yy, bz, crate::AIR);
                }
                self.note_block(bx, yy, bz, crate::AIR);
                self.wake_fluid(bx + 1, yy, bz);
                self.wake_fluid(bx - 1, yy, bz);
                self.wake_fluid(bx, yy + 1, bz);
                self.wake_fluid(bx, yy - 1, bz);
                self.wake_fluid(bx, yy, bz + 1);
                self.wake_fluid(bx, yy, bz - 1);
            }
        }
        // The blast's own particles/sound are emitted by tnt::explosion_effects.
    }

    // ---- Particles / drops ------------------------------------------------

    pub fn drain_shim_particles(&mut self) {
        for sp in shim::take_particles() {
            for k in 0..sp.n.min(64) {
                if self.particles.len() >= MAX_PARTICLES {
                    break;
                }
                let h = sp.seed.wrapping_add(k).wrapping_mul(2_654_435_761);
                let r1 = (h & 255) as f32 / 255.0 - 0.5;
                let r2 = ((h >> 8) & 255) as f32 / 255.0 - 0.5;
                let r3 = ((h >> 16) & 255) as f32 / 255.0 - 0.5;
                let spd = (sp.spread.max(1) as f32) * 0.04;
                self.particles.push(Particle {
                    x: sp.x as f32 / BLOCK as f32,
                    y: sp.y as f32 / BLOCK as f32,
                    z: sp.z as f32 / BLOCK as f32,
                    vx: r1 * spd,
                    vy: (r2.abs() + 0.15) * spd,
                    vz: r3 * spd,
                    life: 20 + ((h >> 24) & 15) as u16,
                    col: sp.col,
                });
            }
        }
    }

    /// Lift any dropped item touching a newly placed block at (bx, by, bz)
    /// onto its top surface (and past any blocks above it), matching the PS1
    /// rule so placing a block never buries a drop.
    pub fn push_drops_up(&mut self, bx: i32, by: i32, bz: i32) {
        const HALF_W: i32 = 5;
        const H: i32 = 10;
        const BLOCK: i32 = crate::BLOCK;
        let x0 = bx * BLOCK;
        let x1 = x0 + BLOCK;
        let y0 = by * BLOCK;
        let y1 = y0 + BLOCK;
        let z0 = bz * BLOCK;
        let z1 = z0 + BLOCK;
        for d in self.drops.iter_mut() {
            if d.item == crate::AIR {
                continue;
            }
            let dx = d.x >> 8;
            let dy = d.y >> 8;
            let dz = d.z >> 8;
            if dx + HALF_W > x0
                && dx - HALF_W < x1
                && dz + HALF_W > z0
                && dz - HALF_W < z1
                && dy + H > y0
                && dy < y1
            {
                let mut top = y1;
                let mut guard = 0;
                while guard < crate::terrain::CH + 4
                    && shim::with_world(|w| w.aabb_collides_dims(dx, top, dz, HALF_W, H))
                {
                    top += BLOCK;
                    guard += 1;
                }
                d.y = top << 8;
                d.vx = 0;
                d.vy = 0;
                d.vz = 0;
            }
        }
    }

    pub fn spawn_drop(&mut self, x: i32, y: i32, z: i32, item: u8, count: u16, seed: u32) {
        self.spawn_stack_drop(
            x,
            y,
            z,
            crate::inventory::ItemStack::new(item, count.min(255) as u8),
            seed,
        );
    }

    /// Spawn a dropped stack preserving its durability (tools/armor/bow).
    pub fn spawn_stack_drop(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        st: crate::inventory::ItemStack,
        seed: u32,
    ) {
        if st.is_empty() || self.drops.len() >= MAX_DROPS {
            return;
        }
        let h = seed.wrapping_mul(2_654_435_761);
        self.drops.push(Drop {
            x: x << 8,
            y: y << 8,
            z: z << 8,
            vx: (((h & 255) as i32) - 128) * 12,
            vy: 1800 + ((h >> 8) & 255) as i32,
            vz: ((((h >> 16) & 255) as i32) - 128) * 12,
            item: st.item,
            count: st.count as u16,
            durability: st.durability,
            age: 0,
            delay: 20,
        });
    }

    fn tick_particles(&mut self) {
        let mut i = 0;
        while i < self.particles.len() {
            let p = &mut self.particles[i];
            p.x += p.vx * 0.05;
            p.y += p.vy * 0.05;
            p.z += p.vz * 0.05;
            p.vy -= 0.18;
            if p.life <= 1 {
                self.particles.swap_remove(i);
            } else {
                p.life -= 1;
                i += 1;
            }
        }
    }

    fn tick_drops(&mut self, player: &mut Player) {
        let mut i = 0;
        while i < self.drops.len() {
            let d = &mut self.drops[i];
            if d.delay > 0 {
                d.delay -= 1;
            }
            d.age = d.age.saturating_add(1);
            if d.age > 6000 {
                self.drops.swap_remove(i);
                continue;
            }
            // Physics in Q8 world units: gravity and simple ground collision.
            d.vy -= 18;
            let nx = d.x + (d.vx >> 8);
            let nz = d.z + (d.vz >> 8);
            let ny = d.y + (d.vy >> 8);
            let bx = crate::floor_div(nx >> 8, BLOCK);
            let bz = crate::floor_div(nz >> 8, BLOCK);
            let by = crate::floor_div(ny >> 8, BLOCK);
            let below = shim::with_world(|w| w.get(w.dim, bx, by - 1, bz));
            let hit_ground = below != crate::AIR
                && !crate::is_water(below)
                && !crate::is_lava(below)
                && !blocks::is_cross_plant(below);
            if crate::floor_div(ny >> 8, BLOCK) < 0 || (hit_ground && d.vy < 0) {
                d.vy = 0;
                d.vx = 0;
                d.vz = 0;
            } else {
                d.x = nx;
                d.y = ny;
                d.z = nz;
            }
            d.vx -= d.vx >> 4;
            d.vz -= d.vz >> 4;
            // Pickup near the player.
            if d.delay == 0 {
                let dx = (d.x >> 8) - player.x;
                let dy = (d.y >> 8) - (player.y + 32);
                let dz = (d.z >> 8) - player.z;
                if dx.abs() < 64 && dz.abs() < 64 && dy.abs() < 96 {
                    let item = d.item;
                    let count = d.count;
                    let durability = d.durability;
                    let st = if durability > 0 {
                        crate::inventory::ItemStack::with_durability(
                            item,
                            count.min(255) as u8,
                            durability,
                        )
                    } else {
                        crate::inventory::ItemStack::new(item, count.min(255) as u8)
                    };
                    let left = player.inv_give_stack(st);
                    player.hotbar_sync();
                    if left.is_empty() {
                        self.drops.swap_remove(i);
                        continue;
                    }
                    d.item = left.item;
                    d.count = left.count as u16;
                    d.durability = left.durability;
                    d.delay = 20;
                    i += 1;
                    continue;
                }
            }
            i += 1;
        }
    }

    // ---- Mob deaths / drops -----------------------------------------------

    fn drain_mob_deaths(&mut self, player: &mut Player) {
        let n = crate::mob::death_count();
        for i in 0..n {
            let (mx, my, mz, kind) = crate::mob::death_at(i);
            let seed = (mx ^ my ^ mz) as u32;
            let mut drop = |item: u8, count: u16, k: u32| {
                self.spawn_drop(
                    mx + BLOCK / 2,
                    my + BLOCK / 2,
                    mz + BLOCK / 2,
                    item,
                    count,
                    seed ^ k,
                );
            };
            match kind {
                crate::mob::PIG | crate::mob::COW => drop(crate::RAW_MEAT, 1 + (seed % 3) as u16, 1),
                crate::mob::SHEEP => {
                    drop(crate::RAW_MEAT, 1 + (seed % 2) as u16, 1);
                    drop(crate::WOOL, 1, 2);
                }
                crate::mob::CHICKEN => drop(crate::RAW_MEAT, 1, 1),
                crate::mob::SPIDER => drop(crate::STRING, 1, 1),
                crate::mob::SKELETON | crate::mob::CHARRED_SK => drop(crate::BONE, 1, 1),
                crate::mob::SAPPER => drop(crate::GUNPOWDER, 1, 1),
                crate::mob::WRAITH => drop(crate::VOID_PEARL, 1, 1),
                crate::mob::EMBER => drop(crate::EMBER_ROD, 1, 1),
                crate::mob::WAILER => drop(crate::WAILER_TEAR, 1, 1),
                _ => {}
            }
        }
        crate::mob::clear_deaths();
        let xp = crate::mob::take_xp();
        if xp > 0 {
            player.xp += xp as i32;
        }
    }

    // ---- Main tick --------------------------------------------------------

    pub fn tick(
        &mut self,
        world: &mut World,
        save: &mut WorldSave,
        day: u32,
    ) -> (i32, bool) {
        let _ctx = shim::enter(world, save);
        self.sim_tick = self.sim_tick.wrapping_add(1);
        let t = self.sim_tick;
        let (px, py, pz) = (save.player.x, save.player.y, save.player.z);

        // Primed TNT first.
        unsafe {
            tnt::PLAYER_POS = (px, py, pz);
        }
        tnt::tick();
        for req in shim::take_blasts() {
            self.apply_blast(req.x, req.y, req.z, req.power, req.seed);
        }

        self.fire_tick();
        self.crop_tick();
        self.sap_tick();
        self.grass_tick(px, pz);

        let bolt_dmg = self.tick_weather(px, pz);

        // Blast knockback into the player.
        let (kx, ky, kz) = tnt::take_kick();
        if kx != 0 || ky != 0 || kz != 0 {
            self.kick[0] = (self.kick[0] + kx * 64 / 3).clamp(-9000, 9000);
            self.kick[1] = (self.kick[1] + ky).clamp(-160, 160);
            self.kick[2] = (self.kick[2] + kz * 64 / 3).clamp(-9000, 9000);
        }

        if t % crate::units::java_ticks(2) as u32 == 0 {
            self.redstone_tick();
        }
        if t % crate::units::java_ticks(5) as u32 == 0 {
            self.fluid_tick();
        }

        // Mobs: spawn, AI, arrows.
        let mut sky = sky_level(day);
        if self.thundering() {
            sky = sky.min(5);
        }
        let burn = undead_burn_time(day);
        crate::mob::update(px, py, pz, sky, burn);
        let contact = crate::mob::contact_damage(px, py, pz);
        let hazard = crate::mob::hazard_damage();
        {
            let player = &mut save.player;
            self.drain_mob_deaths(player);
        }
        self.drain_shim_particles();
        self.tick_particles();
        {
            let player = &mut save.player;
            self.tick_drops(player);
        }
        let travel = {
            let player = &save.player;
            self.portal_tick(player)
        };
        // Sound queue drain is done by Game, which owns the audio mixer.
        let dmg = contact + hazard + bolt_dmg;
        (dmg, travel)
    }

    pub fn portal_tick(&mut self, player: &Player) -> bool {
        let bx = crate::world_to_block_x(player.x);
        let bz = crate::world_to_block_z(player.z);
        let a = shim::get_block_i32(bx, crate::world_to_block_y(player.y + 8), bz);
        let m = shim::get_block_i32(bx, crate::world_to_block_y(player.y + crate::PLAYER_HEIGHT / 2), bz);
        let inside = is_portal(a) || is_portal(m);
        if !inside {
            self.portal_dwell = 0;
            self.portal_immune = 0;
            return false;
        }
        if self.portal_immune > 0 {
            return false;
        }
        self.portal_dwell += 1;
        if self.portal_dwell < 60 {
            return false;
        }
        self.portal_dwell = 0;
        self.portal_immune = 1;
        true
    }

    pub fn portal_target(&self, player: &Player) -> u8 {
        let bx = crate::world_to_block_x(player.x);
        let bz = crate::world_to_block_z(player.z);
        let a = shim::get_block_i32(bx, crate::world_to_block_y(player.y + 8), bz);
        let m = shim::get_block_i32(bx, crate::world_to_block_y(player.y + crate::PLAYER_HEIGHT / 2), bz);
        let sheet = if is_portal(a) { a } else { m };
        let here = shim::current_dim();
        if here != world::DIM_OVERWORLD {
            world::DIM_OVERWORLD
        } else if sheet == crate::VOID_PORTAL {
            world::DIM_VOID
        } else {
            world::DIM_INFERNO
        }
    }
}

fn is_portal(b: u8) -> bool {
    b == crate::PORTAL || b == crate::VOID_PORTAL
}

fn fire_odds(b: u8) -> (u8, u8) {
    match kind_of(b) {
        crate::WOOD => (5, 5),
        crate::PLANK | crate::FENCE | crate::CRAFT_TABLE => (5, 20),
        crate::LEAVES | crate::WOOL | crate::ORANGE_WOOL..=crate::BLACK_WOOL => (30, 60),
        crate::TNT => (15, 100),
        crate::TALL_GRASS | crate::FLOWER_R | crate::FLOWER_Y => (60, 100),
        _ => (0, 0),
    }
}

fn fire_cell(b: u8) -> flame::Cell {
    let (ignite, burn) = fire_odds(b);
    flame::Cell {
        empty: b == crate::AIR,
        ignite,
        burn,
        sturdy: b != crate::AIR
            && !crate::is_water(b)
            && !crate::is_lava(b)
            && !blocks::is_cross_plant(b)
            && !crate::shape::is_shape(b)
            && !matches!(b, crate::LEAVES | crate::CACTUS),
        infinite: b == crate::CINDERSTONE,
        tnt: b == crate::TNT,
    }
}

struct FireEnv<'a> {
    spawns: &'a mut Vec<FireCell>,
    rng: u32,
    raining: bool,
}

fn fire_rain_at(x: i32, y: i32, z: i32, raining: bool) -> bool {
    if !raining || world::precipitation(x, z) != world::PRECIP_RAIN {
        return false;
    }
    let mut yy = y + 1;
    while yy < CH {
        let b = shim::get_block_i32(x, yy, z);
        if b != crate::AIR && !blocks::is_cross_plant(b) {
            return false;
        }
        yy += 1;
    }
    true
}

impl<'a> flame::Env for FireEnv<'a> {
    fn cell(&self, x: i32, y: i32, z: i32) -> flame::Cell {
        fire_cell(shim::get_block_i32(x, y, z))
    }
    fn rand(&mut self, n: u32) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) % n
    }
    fn raining(&self) -> bool {
        self.raining
    }
    fn near_rain(&self, x: i32, y: i32, z: i32) -> bool {
        let r = self.raining;
        fire_rain_at(x, y, z, r)
            || fire_rain_at(x + 1, y, z, r)
            || fire_rain_at(x - 1, y, z, r)
            || fire_rain_at(x, y, z + 1, r)
            || fire_rain_at(x, y, z - 1, r)
    }
    fn rain_at(&self, x: i32, y: i32, z: i32) -> bool {
        fire_rain_at(x, y, z, self.raining)
    }
    fn spawn_fire(&mut self, x: i32, y: i32, z: i32, age: u8) {
        if self.spawns.len() < 8 && shim::get_block_i32(x, y, z) == crate::AIR {
            shim::set_block_i32(x, y, z, crate::FIRE);
            let r = self.rand(10);
            let d = crate::units::java_ticks(flame::tick_delay(r) as i32) as u16;
            self.spawns.push(FireCell { x, y, z, age, due: d });
        }
    }
    fn burn_to_fire(&mut self, x: i32, y: i32, z: i32, age: u8) {
        shim::record_edit(x, y, z, crate::AIR);
        shim::set_block_i32(x, y, z, crate::AIR);
        self.spawn_fire(x, y, z, age);
    }
    fn burn_away(&mut self, x: i32, y: i32, z: i32) {
        shim::record_edit(x, y, z, crate::AIR);
        shim::set_block_i32(x, y, z, crate::AIR);
    }
    fn prime(&mut self, x: i32, y: i32, z: i32) -> bool {
        tnt::prime(x, y, z, tnt::FUSE_FULL)
    }
}

// ---- Day/sky helpers used by mob spawning ---------------------------------

fn sky_level(t: u32) -> i32 {
    let tod = (t % crate::DAY_LEN) as f32 / crate::DAY_LEN as f32;
    // 0 sunrise, 0.25 noon, 0.5 sunset, 0.75 midnight; internal light 4..15.
    let sun = (tod * std::f32::consts::TAU).sin();
    let day = ((sun + 0.5) / 0.9).clamp(0.0, 1.0);
    (4.0 + 11.0 * day) as i32
}

fn undead_burn_time(t: u32) -> bool {
    sky_level(t) >= 12
}


/// Java blast resistance in hundredths (game/src/main.rs blast_resistance100).
pub fn blast_resistance100(b: u8) -> i32 {
    match kind_of(b) {
        crate::GRASS | crate::CLAY => 60,
        crate::DIRT | crate::SAND | crate::SINK_SAND => 50,
        crate::STONE | crate::COBBLE | crate::BRICK | crate::SLAB | crate::STAIRS_N
        | crate::STAIRS_E | crate::STAIRS_S | crate::STAIRS_W => 600,
        crate::WOOD => 200,
        crate::LEAVES | crate::SNOW | crate::BED => 20,
        crate::COAL_ORE | crate::IRON_ORE | crate::GOLD_ORE | crate::DIAMOND_ORE => 300,
        crate::GLASS | crate::LUMISTONE => 30,
        crate::CHEST | crate::CRAFT_TABLE | crate::JUKEBOX => 250,
        crate::PLANK | crate::FENCE | crate::DOOR_C | crate::SIGN => 300,
        crate::FURNACE => 350,
        crate::PISTON | crate::PISTON_HEAD => 150,
        crate::LEVER => 50,
        crate::WOOL | crate::ORANGE_WOOL..=crate::BLACK_WOOL => 80,
        crate::LADDER | crate::CACTUS | crate::CINDERSTONE => 40,
        crate::VOID_STONE => 900,
        crate::ENCHANT | crate::OBSIDIAN => 120_000,
        crate::WIRE | crate::TORCH | crate::RSTORCH | crate::TNT | crate::WHEAT
        | crate::WHEAT_RIPE | crate::SAPLING | crate::FLOWER_R | crate::FLOWER_Y
        | crate::TALL_GRASS | crate::SUGAR_CANE | crate::FIRE | crate::PORTAL
        | crate::EMBER_CAP => 0,
        crate::VOID_PORTAL => 360_000_000,
        _ if crate::is_water(b) || crate::is_lava(b) => 10_000,
        _ => 300,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grown_tree_edit_log_holds_the_whole_tree() {
        let _g = crate::TEST_MODE_LOCK.lock().unwrap();
        crate::mode::reset();
        crate::mode::set_flat(true);
        let mut world = World::new(0, 0);
        let mut save = WorldSave::new(Player::new_at(0, 4 * BLOCK, 0), 0, 0, 0);
        world.clear(0, 0);
        world.ensure_chunk(0, 0, &save.edits);
        {
            let _ctx = crate::shim::enter(&mut world, &mut save);
            let mut sim = Sim::new();
            assert!(sim.grow_tree(4, 4, 4));
            assert_eq!(save.edits.get(0, 4, 7, 4), Some(crate::WOOD));
            assert_eq!(save.edits.get(0, 5, 6, 4), Some(crate::LEAVES));
            assert_eq!(save.edits.get(0, 4, 8, 4), Some(crate::LEAVES));
        }
        let payload = crate::save::serialize(&save);
        let back = crate::save::deserialize(&payload).expect("save round trip");
        assert_eq!(back.edits.get(0, 4, 7, 4), Some(crate::WOOD));
        assert_eq!(back.edits.get(0, 5, 6, 4), Some(crate::LEAVES));
        assert_eq!(back.edits.get(0, 4, 8, 4), Some(crate::LEAVES));
        crate::mode::reset();
    }
}
