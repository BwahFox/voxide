//! End-to-end smoke tests for the true native port: the binary runs the PS1
//! game source through the host platform layer and renders a frame via the
//! PS1 GPU command stream.

use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_voxide-pc")
}

/// Run the binary with an isolated, nonexistent PC settings file so tests do
/// not depend on the user's F2 settings (resolution/widescreen/fps).
fn command() -> Command {
    let mut c = Command::new(bin());
    c.env("VOXIDE_CONFIG", "/dev/null");
    c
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

fn check_ppm(path: &std::path::Path, want_w: usize, want_h: usize) -> (usize, usize, usize) {
    let bytes = std::fs::read(path).unwrap();
    let header_end = bytes.windows(3).position(|w| w == b"255").unwrap() + 4;
    assert_eq!(&bytes[..2], b"P6");
    let header = std::str::from_utf8(&bytes[..header_end]).unwrap();
    let mut parts = header.lines();
    assert_eq!(parts.next(), Some("P6"));
    let dims = parts.next().unwrap();
    let wh: Vec<usize> = dims.split_whitespace().map(|s| s.parse().unwrap()).collect();
    assert_eq!(wh, vec![want_w, want_h]);
    let pixels = &bytes[header_end..];
    assert_eq!(pixels.len(), want_w * want_h * 3);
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
    let out = command()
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
            "--native-res",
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
    let (nonblack, colors, _) = check_ppm(&shot, 320, 240);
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
    let out = command()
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
            "--native-res",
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
    let (nonblack, colors, _) = check_ppm(&shot, 320, 240);
    assert!(nonblack > 30_000, "loaded world frame mostly black: {nonblack}");
    assert!(colors > 20, "loaded world frame has too few colors: {colors}");
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn enhanced_resolution_and_geometry_correction_work() {
    let dir = temp_dir("enhanced");
    let card = dir.join("card.mcd");
    let png_default = dir.join("default.ppm");
    let png_native = dir.join("native.ppm");
    let png_geo = dir.join("geo.ppm");
    let out = command()
        .args([
            "--headless",
            "--skip-intro",
            "--new-world",
            "--seed",
            "42",
            "--card",
            card.to_str().unwrap(),
            "--shot",
            png_default.to_str().unwrap(),
            "--frames",
            "24",
            "--speed",
            "4",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let (nonblack, colors, _) = check_ppm(&png_default, 640, 480);
    assert!(nonblack > 120_000, "enhanced frame mostly black: {nonblack}");
    assert!(colors > 20, "enhanced frame has too few colors: {colors}");

    let cases: [(&[&str], &std::path::Path); 2] = [
        (&["--native-res"], png_native.as_path()),
        (&["--res", "1"], png_geo.as_path()),
    ];
    for (args, out_path) in cases {
        let mut cmd = command();
        cmd.args([
            "--headless",
            "--skip-intro",
            "--new-world",
            "--seed",
            "42",
            "--card",
            card.to_str().unwrap(),
            "--shot",
            out_path.to_str().unwrap(),
            "--frames",
            "24",
            "--speed",
            "4",
        ]);
        cmd.args(args);
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let (nb, colors, _) = check_ppm(out_path, 320, 240);
        assert!(nb > 30_000);
        assert!(colors > 20);
    }
    let a = std::fs::read(&png_native).unwrap();
    let b = std::fs::read(&png_geo).unwrap();
    assert_ne!(a, b, "geometry correction should change the rendered world frame");

    // Texture filter path at a higher scale runs and still produces a frame.
    let png_filter = dir.join("filter.ppm");
    let out = command()
        .args([
            "--headless",
            "--skip-intro",
            "--new-world",
            "--seed",
            "42",
            "--card",
            card.to_str().unwrap(),
            "--res",
            "3",
            "--texture-filter",
            "--shot",
            png_filter.to_str().unwrap(),
            "--frames",
            "16",
            "--speed",
            "4",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let (nb, colors, _) = check_ppm(&png_filter, 960, 720);
    assert!(nb > 250_000);
    assert!(colors > 20);
    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn widescreen_renders_a_true_wide_framebuffer() {
    let dir = temp_dir("widescreen");
    let card = dir.join("card.mcd");
    let shot = dir.join("wide.ppm");
    let out = command()
        .args([
            "--headless",
            "--skip-intro",
            "--new-world",
            "--seed",
            "42",
            "--card",
            card.to_str().unwrap(),
            "--widescreen",
            "--res",
            "1",
            "--shot",
            shot.to_str().unwrap(),
            "--frames",
            "40",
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
    // 426x240 native framebuffer (16:9), widened FOV rendered edge to edge -
    // not a stretched 320x240 image with black bars.
    let (nonblack, colors, _) = check_ppm(&shot, 426, 240);
    assert!(nonblack > 80_000, "wide frame mostly black: {nonblack}");
    assert!(colors > 20, "wide frame has too few colors: {colors}");
    let bytes = std::fs::read(&shot).unwrap();
    let header_end = bytes.windows(3).position(|w| w == b"255").unwrap() + 4;
    let px = &bytes[header_end..];
    let at = |x: usize, y: usize| {
        let i = (y * 426 + x) * 3;
        [px[i], px[i + 1], px[i + 2]]
    };
    // Both outer edges carry the sky/world rather than black pillarbox bars.
    assert_ne!(at(0, 120), [0, 0, 0], "left edge is black");
    assert_ne!(at(425, 120), [0, 0, 0], "right edge is black");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_socket_exposes_state_and_steps_with_mouse() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    let dir = temp_dir("agent");
    let card = dir.join("card.mcd");
    // Find an ephemeral port, then release it for the child server.
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let addr = format!("127.0.0.1:{port}");
    let mut child = command()
        .args([
            "--headless",
            "--skip-intro",
            "--new-world",
            "--seed",
            "42",
            "--card",
            card.to_str().unwrap(),
            "--agent-listen",
            &addr,
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut stream = None;
    for _ in 0..200 {
        if let Ok(s) = TcpStream::connect(&addr) {
            stream = Some(s);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let stream = stream.expect("agent server did not listen");
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut writer = stream;
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.contains("\"type\":\"state\""), "{line}");
    assert!(line.contains("\"in_world\":true"), "{line}");
    assert!(line.contains("\"menu_name\":\"world\""), "{line}");
    assert!(line.contains("\"name\":\"DIRT\""), "inventory names missing: {line}");

    // Open the inventory with Triangle (bit 12) over two stepped frames.
    writer
        .write_all(b"{\"op\":\"step\",\"frames\":2,\"buttons\":4096}\n")
        .unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    assert!(line.contains("\"menu_name\":\"inventory\""), "{line}");

    // Hover the first hotbar storage slot (raw 94,116) and left-click it.
    writer
        .write_all(b"{\"op\":\"mouse\",\"x\":94,\"y\":116}\n{\"op\":\"step\",\"frames\":1}\n")
        .unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    assert!(line.contains("\"cur_y\":3"), "{line}");
    writer
        .write_all(b"{\"op\":\"mouse\",\"click\":\"left\"}\n{\"op\":\"step\",\"frames\":1}\n")
        .unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    assert!(
        line.contains("\"carry\":{\"id\":2,\"name\":\"DIRT\",\"count\":16"),
        "{line}"
    );

    writer.write_all(b"{\"op\":\"quit\"}\n").unwrap();
    let status = child.wait().unwrap();
    assert!(status.success());
    let _ = std::fs::remove_dir_all(&dir);
}
