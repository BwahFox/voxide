use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    // Linux/Unix uses SDL2; the legacy Windows 98 build uses the Win32 GDI
    // backend in voxide-host/src/win98.rs and links only user32/gdi32/kernel32.
    if env::var("CARGO_FEATURE_LEGACY_WIN98").is_err() {
        println!("cargo:rustc-link-lib=SDL2");
        println!("cargo:rustc-link-lib=SDL2_mixer");
    }

    // Generate host-compilable copies of the shared PS1 source files into
    // OUT_DIR. The copies keep the code in lock-step with game/src (read on
    // every build, rerun-if-changed) but:
    //   * drop the MIPS-only `#[optimize(...)]` attributes (unstable, and a
    //     no-op on the host);
    //   * turn inner doc comments into ordinary comments so they can be
    //     include!()d inside a module;
    //   * append the PC-only texel accessor used by the shared texture atlas.
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let game_src = manifest
        .parent()
        .expect("pc crate lives at <repo>/pc")
        .join("game")
        .join("src");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());

    // Extract the tiny PS1 BASIC bitmap font from psx-font (the crate itself
    // pulls in the PS1 GPU/VRAM crates that need nightly, while the PC port
    // only wants the 1 KiB glyph bitmap).
    let font_src = manifest
        .parent()
        .expect("pc crate lives at <repo>/pc")
        .join(".psoxide")
        .join("sdk")
        .join("crates")
        .join("psx-font")
        .join("src")
        .join("fonts")
        .join("basic.rs");
    println!("cargo:rerun-if-changed={}", font_src.display());
    let font_text = fs::read_to_string(&font_src)
        .unwrap_or_else(|e| panic!("read {}: {e}", font_src.display()));
    let start = font_text
        .find("pub const BASIC_BITMAP")
        .expect("BASIC_BITMAP in basic.rs");
    let end_rel = font_text[start..]
        .find("\n];")
        .expect("end of BASIC_BITMAP");
    let bitmap = &font_text[start..start + end_rel + 3];
    let font_out = out.join("basic_font.rs");
    fs::write(&font_out, bitmap).expect("write basic_font.rs");

    let files = [
        "bstate.rs",
        "mode.rs",
        "inventory.rs",
        "layoutfile.rs",
        "introdata.rs",
        "edits.rs",
        "shape.rs",
        "texdata.rs",
        "tex.rs",
        "units.rs",
        "music_plan.rs",
        "musicdata.rs",
        "card_icon.rs",
        "demo.rs",
        "blast.rs",
        "flame.rs",
        "redstone.rs",
        "mob.rs",
        "sleep.rs",
        "bow.rs",
    ];
    for name in files {
        let src_path = game_src.join(name);
        println!("cargo:rerun-if-changed={}", src_path.display());
        let src = fs::read_to_string(&src_path)
            .unwrap_or_else(|e| panic!("read {}: {e}", src_path.display()));
        let mut dst = String::with_capacity(src.len() + 512);
        for line in src.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("#[optimize(")
                || trimmed.starts_with("#[cfg_attr(not(test), optimize(")
            {
                continue;
            }
            if trimmed.starts_with("//!") {
                dst.push_str("//");
                dst.push_str(&trimmed[3..]);
                dst.push('\n');
            } else {
                dst.push_str(line);
                dst.push('\n');
            }
        }
        if name == "tex.rs" {
            dst.push_str(TEX_HOST_HELPER);
        }
        let dst_path = out.join(name);
        fs::write(&dst_path, dst)
            .unwrap_or_else(|e| panic!("write {}: {e}", dst_path.display()));
    }
}

const TEX_HOST_HELPER: &str = r#"

/// PC port helper: RGB colour of a texel in an atlas tile, or None where the
/// texel is index 0 with a zero palette entry (the PS1 transparent colour).
pub fn host_tile_texel(tile: u8, x: usize, y: usize) -> Option<(u8, u8, u8)> {
    let idx = (texel(tile, x, y) & 0x0F) as usize;
    let pal = palette_for(tile);
    if idx == 0 && pal[0] == (0, 0, 0) {
        return None;
    }
    Some(pal[idx])
}

/// PC port helper: RGB colour of a texel in a material row (a tile or one of
/// the extra colored-wool rows past TILE_COUNT).
/// PC port helper: a texel of the shared T_HIDE mob-body tile coloured by a
/// mob kind's face-tile palette (indices 0..3 are its skin ramp).
pub fn host_hide_texel(face_tile: u8, x: usize, y: usize) -> Option<(u8, u8, u8)> {
    let idx = (texel(T_HIDE, x, y) & 0x0F) as usize;
    let pal = palette_for(face_tile);
    if idx == 0 && pal[0] == (0, 0, 0) {
        return None;
    }
    Some(pal[idx])
}

pub fn host_material_texel(material: u8, x: usize, y: usize) -> Option<(u8, u8, u8)> {
    let tile = material_tile(material);
    let idx = (texel(tile, x, y) & 0x0F) as usize;
    let pal = if (material as usize) >= TILE_COUNT && (material as usize) < MATERIAL_COUNT {
        wool_palette(material as usize - TILE_COUNT + 1)
    } else {
        palette_for(tile)
    };
    if idx == 0 && pal[0] == (0, 0, 0) {
        return None;
    }
    Some(pal[idx])
}
"#;
