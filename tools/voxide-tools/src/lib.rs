#![feature(optimize_attribute)]
//! VoXide dev tools. Each module backs one binary under `src/bin`.

use std::path::{Path, PathBuf};

#[allow(missing_docs)]
#[path = "../../../game/src/edits.rs"]
pub mod edits;
#[allow(missing_docs)]
#[path = "../../../game/src/demo.rs"]
pub mod demo;
#[allow(missing_docs)]
#[path = "../../../game/src/layoutfile.rs"]
pub mod layoutfile;
pub mod inflate;
pub mod music;
pub mod pack;
pub mod png;
pub mod profile;
pub mod save;
pub mod sfx;
pub mod tapes;

/// The repository root (this crate sits in `tools/voxide-tools`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
