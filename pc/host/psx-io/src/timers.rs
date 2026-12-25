//! Root counters: enough wall-clock time for `slack` and the pad setup wait.

use psx_hw::timers as reg;
use std::sync::OnceLock;
use std::time::Instant;

static BASE: OnceLock<Instant> = OnceLock::new();

fn elapsed_ticks() -> u32 {
    let b = BASE.get_or_init(Instant::now);
    // Root counter 2: system clock / 8 = 4,233,600 Hz.
    (b.elapsed().as_secs_f64() * 4_233_600.0) as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Timer {
    Timer0 = 0,
    Timer1 = 1,
    Timer2 = 2,
}

pub fn counter(t: Timer) -> u16 {
    match t {
        Timer::Timer0 => {
            use std::sync::atomic::{AtomicU16, Ordering};
            static LAST: AtomicU16 = AtomicU16::new(0);
            // Setup/clock waits read this; advance a little each read so
            // bounded clock loops finish promptly.
            LAST.fetch_add(64, Ordering::Relaxed).wrapping_add(64)
        }
        Timer::Timer1 => elapsed_ticks() as u16,
        Timer::Timer2 => elapsed_ticks() as u16,
    }
}

pub fn set_counter(_t: Timer, _value: u16) {}
pub fn set_mode(_t: Timer, _mode: u16) {}
pub fn mode(_t: Timer) -> u16 { 0 }
pub fn set_target(_t: Timer, _value: u16) {}
