//! Host-side PlayStation 1 GPU command interpreter and VRAM rasterizer.
//!
//! Vendored from PSoXide-emulator's `emulator-core` GPU (GPL-2.0-or-later,
//! same license as VoXide Deluxe), with the emulator's save-state serde and
//! timing diagnostics left out. The native port feeds it the exact GP0/GP1
//! command stream the PS1 game produces through the host `psx-io` shim so
//! rendering matches the console software path without emulating a CPU.

#![allow(dead_code, unused_imports, unused_variables, clippy::all)]

#[macro_export]
macro_rules! env_flag {
    ($name:literal) => {{
        static FLAG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *FLAG.get_or_init(|| std::env::var_os($name).is_some())
    }};
}

pub mod gpu;
pub mod hardware_target;
pub mod pc;
pub mod vram;

pub use gpu::*;
pub use vram::{Vram, VRAM_HEIGHT, VRAM_WIDTH};
