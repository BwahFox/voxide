//! Host interrupt-mask stubs.

pub fn without_interrupts<R>(f: impl FnOnce() -> R) -> R { f() }
pub fn set_mask(_mask: u32) {}
pub fn mask() -> u32 { 0 }
pub fn acknowledge(_bits: u32) {}
pub fn disable_cpu_interrupts() -> bool { false }
pub fn restore_cpu_interrupts(_enabled: bool) {}
pub fn polling_keep() -> u32 { 0 }
