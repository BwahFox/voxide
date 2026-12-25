//! End-to-end smoke tests for the true native port: the binary runs the PS1
//! game source through the host platform layer and renders a frame via the
//! PS1 GPU command stream.

use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_voxide-pc")
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "voxide-true-{}-{}-{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn check_ppm(path: &std::path::Path) -> (usize, usize, usize) {
    let bytes = std::fs::read(path).unwrap();
    let header_end = bytes.windows(3).position(|w| w == b"255").unwrap() + 4;
    assert_eq!(&bytes[..2], b"P6");
    let header = std::str::from_utf8(&bytes[..header_end]).unwrap();
    let mut parts = header.lines();
    assert_eq!(parts.next(), Some("P6"));
    let dims = parts.next().unwrap();
    let wh: Vec<usize> = dims.split_whitespace().map(|s| s.parse().unwrap()).collect();
    assert_eq!(wh, vec![320, 240]);
    let pixels = &bytes[header_end..];
    assert_eq!(pixels.len(), 320 * 240 * 3);
    let mut nonblack = 0usize;
    let mut colors = std::collections::HashSet::new();
    for px in pixels.chunks_exact(3) {
        if px != [0, 0, 0] {
            nonblack += 1;
        }
        if colors.len() < 4096 {
            colors.insert((px[0], px[1], px[2]));
        }
    }
    (nonblack, colors.len(), pixels.len())
}

#[test]
fn headless_new_world_renders_with_the_ps1_gpu_path() {
    let dir = temp_dir("newworld");
    let card = dir.join("card.mcd");
    let shot = dir.join("world.ppm");
    let out = Command::new(bin())
        .args([
            "--headless",
            "--skip-intro",
            "--new-world",
            "--seed",
            "42",
            "--card",
            card.to_str().unwrap(),
            "--shot",
            shot.to_str().unwrap(),
            "--frames",
            "30",
            "--speed",
            "4",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(logs.contains("voxide: world ready"), "{logs}");
    let (nonblack, colors, _) = check_ppm(&shot);
    assert!(nonblack > 30_000, "world frame mostly black: {nonblack}");
    assert!(colors > 20, "world frame has too few colors: {colors}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn headless_load_slot_reads_a_ps1_card_world() {
    let dir = temp_dir("loadslot");
    let card_path = dir.join("card.mcd");
    let mut p = voxide_pc::save::Player::new_at(5 * 64 + 32, 40 * 64, 7 * 64 + 32);
    p.stock.slots[0] = voxide_pc::inventory::ItemStack::new(2, 33);
    p.hotbar_sync();
    let mut ws = voxide_pc::save::WorldSave::new(p, 0, 8, 8);
    ws.name = *b"TRUEPORT";
    let payload = voxide_pc::save::serialize(&ws);
    let mut cf = voxide_pc::card::CardFile::open(&card_path).unwrap();
    cf.format().unwrap();
    cf.write("BESLES-00000VOXIDE01", "VOXIDE DELUXE", &payload)
        .unwrap();
    cf.save().unwrap();

    let shot = dir.join("loaded.ppm");
    let out = Command::new(bin())
        .args([
            "--headless",
            "--skip-intro",
            "--card",
            card_path.to_str().unwrap(),
            "--load-slot",
            "1",
            "--shot",
            shot.to_str().unwrap(),
            "--frames",
            "30",
            "--speed",
            "4",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let logs = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(logs.contains("voxide: world ready"), "{logs}");
    assert!(!logs.contains("SAVE CANNOT BE READ"), "{logs}");
    let (nonblack, colors, _) = check_ppm(&shot);
    assert!(nonblack > 30_000, "loaded world frame mostly black: {nonblack}");
    assert!(colors > 20, "loaded world frame has too few colors: {colors}");
    let _ = std::fs::remove_dir_all(&dir);
}
