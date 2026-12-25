//! Host wrapper around the SDK's `psx-gte` crate.
//!
//! The module sources stay the upstream `.psoxide` files; only `host` (the
//! per-thread software GTE shim) is ours so the native port can record
//! high-precision projected vertices for geometry correction while keeping the
//! bit-exact PS1 GTE simulation the game expects.

#![allow(dead_code, unused_imports, clippy::all)]

#[path = "../../../../.psoxide/sdk/crates/psx-gte/src/lighting.rs"]
pub mod lighting;
#[path = "../../../../.psoxide/sdk/crates/psx-gte/src/math.rs"]
pub mod math;
#[path = "../../../../.psoxide/sdk/crates/psx-gte/src/ops.rs"]
pub mod ops;
#[path = "../../../../.psoxide/sdk/crates/psx-gte/src/regs.rs"]
pub mod regs;
#[path = "../../../../.psoxide/sdk/crates/psx-gte/src/scene.rs"]
pub mod scene;
#[path = "../../../../.psoxide/sdk/crates/psx-gte/src/transform.rs"]
pub mod transform;

pub use psx_hw::gte as encoding;

pub mod host;
