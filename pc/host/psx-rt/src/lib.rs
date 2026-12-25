//! Host runtime shim: the PS1 game and SDK crates keep calling
//! `psx_rt::interrupts`, `psx_rt::present`, `psx_rt::scratchpad` and
//! `psx_rt::tty`; here those map to the native clock, Presenter and stdout.

pub mod interrupts;
pub mod present;
pub mod scratchpad;
pub mod tty;

pub use voxide_host::skip_intro as host_skip_intro;

pub use voxide_host::{start_demo_cd as host_start_demo_cd, start_load_slot as host_start_load_slot, start_new_world as host_start_new_world};
