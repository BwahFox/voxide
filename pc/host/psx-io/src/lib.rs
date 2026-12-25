//! Host-side replacement for the PSoXide `psx-io` crate.
//!
//! The PS1 game and the higher SDK crates keep their normal `psx_io::*`
//! imports; this crate routes those hardware accesses to the native platform
//! layer: GPU commands go to the vendored PS1 GPU rasterizer, DMA walks the
//! real ordering-table chains produced by the game, the CD subsystem serves
//! the repo's cooked assets, SIO0 models a DualShock and memory card, and the
//! SPU has a register/RAM model.

#![allow(dead_code, unused_imports, clippy::all)]

pub mod cd;
pub mod controller_port;
pub mod dma;
pub mod gpu;
pub mod host_spu;
pub mod irq;
pub mod iso;
pub mod periph;
pub mod timers;
pub mod ui;
pub mod agent;

/// Low-level MMIO shims are never called by the host SDK paths, but some
/// crates still name them; keep harmless stubs.
pub unsafe fn read_u32(_addr: u32) -> u32 { 0 }
pub unsafe fn read_u16(_addr: u32) -> u16 { 0 }
pub unsafe fn read_u8(_addr: u32) -> u8 { 0 }
pub unsafe fn write_u32(_addr: u32, _value: u32) {}
pub unsafe fn write_u16(_addr: u32, _value: u16) {}
pub unsafe fn write_u8(_addr: u32, _value: u8) {}
