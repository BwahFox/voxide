use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo = manifest.join("../../..");
    let src = repo.join(".psoxide/sdk/crates/psx-spu/src/lib.rs");
    println!("cargo:rerun-if-changed={}", src.display());
    let text = fs::read_to_string(&src).expect("read psx-spu source");
    let mut out = String::with_capacity(text.len() + 512);
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("#![") || t.starts_with("//!") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    // Replace the bare-MMIO register helpers with host register-file calls.
    let text = out;
    let mut out = String::with_capacity(text.len() + 512);
    let mut rest = text.as_str();
    let mut done_w = false;
    let mut done_r = false;
    while let Some(pos) = rest.find("fn write_reg16") {
        if done_w {
            out.push_str(rest);
            rest = "";
            break;
        }
        // Back up to the preceding cfg/inline attributes block.
        let head = &rest[..pos];
        let cut = head.rfind("\n#[cfg(not(test))]").unwrap_or(pos);
        out.push_str(&head[..cut]);
        // Find the function's closing brace.
        let after_name = &rest[pos..];
        let open = after_name.find('{').unwrap();
        let mut depth = 0i32;
        let mut end = 0usize;
        let bytes = after_name.as_bytes();
        for (i, &b) in bytes.iter().enumerate().skip(open) {
            if b == b'{' { depth += 1; }
            if b == b'}' { depth -= 1; if depth == 0 { end = i + 1; break; } }
        }
        out.push_str("#[inline]\nfn write_reg16(addr: u32, value: u16) { psx_io::host_spu::write_reg(addr, value); }");
        rest = &after_name[end..];
        done_w = true;
    }
    if !rest.is_empty() { out.push_str(rest); }
    let mut rest = out.as_str();
    let mut out = String::with_capacity(rest.len() + 512);
    while let Some(pos) = rest.find("fn read_reg16") {
        if done_r {
            out.push_str(rest);
            rest = "";
            break;
        }
        let head = &rest[..pos];
        let cut = head.rfind("\n#[cfg(not(test))]").unwrap_or(pos);
        out.push_str(&head[..cut]);
        let after_name = &rest[pos..];
        let open = after_name.find('{').unwrap();
        let mut depth = 0i32;
        let mut end = 0usize;
        let bytes = after_name.as_bytes();
        for (i, &b) in bytes.iter().enumerate().skip(open) {
            if b == b'{' { depth += 1; }
            if b == b'}' { depth -= 1; if depth == 0 { end = i + 1; break; } }
        }
        out.push_str("#[inline]\nfn read_reg16(addr: u32) -> u16 { psx_io::host_spu::read_reg(addr) }");
        rest = &after_name[end..];
        done_r = true;
    }
    if !rest.is_empty() { out.push_str(rest); }
    let dst = PathBuf::from(env::var("OUT_DIR").unwrap()).join("spu_lib.rs");
    fs::write(&dst, out).expect("write spu_lib.rs");
}
