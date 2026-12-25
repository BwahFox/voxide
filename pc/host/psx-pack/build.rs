use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo = manifest.join("../../..");
    let src = repo.join(".psoxide/sdk/crates/psx-pack/src");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    for name in ["lib.rs", "cd.rs", "visibility.rs"] {
        println!("cargo:rerun-if-changed={}", src.join(name).display());
    }
    let mut lib = fs::read_to_string(src.join("lib.rs")).expect("read psx-pack lib.rs");
    let mut out = String::with_capacity(lib.len() + 256);
    for line in lib.lines() {
        let t = line.trim_start();
        if t.starts_with("#![") || t.starts_with("//!") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    lib = out;
    let cd_path = out_dir.join("cd.rs");
    let vis_path = src.join("visibility.rs");
    lib = lib.replace(
        "pub mod cd;",
        &format!("#[path = {:?}] pub mod cd;", cd_path.to_string_lossy()),
    );
    lib = lib.replace(
        "pub mod visibility;",
        &format!("#[path = {:?}] pub mod visibility;", vis_path.to_string_lossy()),
    );
    fs::write(out_dir.join("pack_lib.rs"), lib).expect("write pack_lib.rs");

    let cd = fs::read_to_string(src.join("cd.rs")).expect("read psx-pack cd.rs");
    let mut cd_out = String::with_capacity(cd.len());
    for line in cd.lines() {
        if line.trim() == "#[cfg(target_arch = \"mips\")]" {
            continue;
        }
        cd_out.push_str(line);
        cd_out.push('\n');
    }
    fs::write(cd_path, cd_out).expect("write cd.rs");
}
