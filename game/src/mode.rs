//! Per-world options stored in the save and chosen on the create screen:
//! game mode (survival or creative), difficulty (normal or peaceful), world
//! type (normal terrain, flat or Sky Islands) and the locked time of day.

/// Save flag bits (version 18's one-byte flags field, later bits added).
pub const FLAG_CREATIVE: u8 = 1;
pub const FLAG_FLAT: u8 = 2;
pub const FLAG_PEACEFUL: u8 = 4;
pub const FLAG_SKY: u8 = 8;
pub const FLAG_TIME_LOCK: u8 = 16;
/// All flags this build understands (older loaders masked with 7).
pub const FLAG_MASK: u8 = FLAG_CREATIVE | FLAG_FLAT | FLAG_PEACEFUL | FLAG_SKY | FLAG_TIME_LOCK;

static mut CREATIVE: bool = false;
static mut FLAT: bool = false;
static mut PEACEFUL: bool = false;
static mut SKY: bool = false;
static mut TIME_LOCK: bool = false;

/// Creative mode: flight, no damage or hunger, instant mining, unlimited
/// blocks and the whole item catalogue in the inventory.
#[inline]
pub fn creative() -> bool {
    unsafe { CREATIVE }
}

/// The flat world generator (an overworld of grass over dirt over bedrock).
#[inline]
pub fn flat() -> bool {
    unsafe { FLAT }
}

/// Peaceful difficulty: no hostile mobs spawn or hurt the player.
#[inline]
pub fn peaceful() -> bool {
    unsafe { PEACEFUL }
}

/// Sky Islands overworld generator (floating islands instead of terrain).
#[inline]
pub fn sky() -> bool {
    unsafe { SKY }
}

/// Time-of-day lock: the world clock does not advance on its own.
#[inline]
pub fn time_locked() -> bool {
    unsafe { TIME_LOCK }
}

pub fn set_creative(on: bool) {
    unsafe { CREATIVE = on };
}

pub fn set_peaceful(on: bool) {
    unsafe { PEACEFUL = on };
}

pub fn set_flat(on: bool) {
    unsafe {
        FLAT = on;
        if on {
            SKY = false;
        }
    };
}

pub fn set_sky(on: bool) {
    unsafe {
        SKY = on;
        if on {
            FLAT = false;
        }
    };
}

pub fn set_time_locked(on: bool) {
    unsafe { TIME_LOCK = on };
}

pub fn flags() -> u8 {
    (creative() as u8) * FLAG_CREATIVE
        | (flat() as u8) * FLAG_FLAT
        | (peaceful() as u8) * FLAG_PEACEFUL
        | (sky() as u8) * FLAG_SKY
        | (time_locked() as u8) * FLAG_TIME_LOCK
}

pub fn apply_flags(flags: u8) {
    unsafe {
        CREATIVE = flags & FLAG_CREATIVE != 0;
        PEACEFUL = flags & FLAG_PEACEFUL != 0;
        FLAT = flags & FLAG_FLAT != 0;
        SKY = flags & FLAG_SKY != 0;
        if FLAT {
            SKY = false;
        }
        TIME_LOCK = flags & FLAG_TIME_LOCK != 0;
    }
}

/// Back to a plain survival world at the title screen.
pub fn reset() {
    apply_flags(0);
}
