//! Per-world options stored in the save and chosen on the create screen:
//! game mode (survival or creative), difficulty (normal or peaceful) and
//! world type (normal terrain or flat).

/// Save flag bits (version 18's one-byte flags field).
pub const FLAG_CREATIVE: u8 = 1;
pub const FLAG_FLAT: u8 = 2;
pub const FLAG_PEACEFUL: u8 = 4;

static mut CREATIVE: bool = false;
static mut FLAT: bool = false;
static mut PEACEFUL: bool = false;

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

pub fn set_creative(on: bool) {
    unsafe { CREATIVE = on };
}

pub fn set_peaceful(on: bool) {
    unsafe { PEACEFUL = on };
}

pub fn set_flat(on: bool) {
    unsafe { FLAT = on };
}

pub fn flags() -> u8 {
    (creative() as u8) * FLAG_CREATIVE
        | (flat() as u8) * FLAG_FLAT
        | (peaceful() as u8) * FLAG_PEACEFUL
}

pub fn apply_flags(flags: u8) {
    unsafe {
        CREATIVE = flags & FLAG_CREATIVE != 0;
        FLAT = flags & FLAG_FLAT != 0;
        PEACEFUL = flags & FLAG_PEACEFUL != 0;
    }
}

/// Back to a plain survival world at the title screen.
pub fn reset() {
    apply_flags(0);
}
