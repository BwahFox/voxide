//! End-to-end CLI tests: card creation, PS1 filesystem listing, import/export
//! and save inspection. These exercise the same binary users run.

use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_voxide-pc")
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "voxide-pc-cli-{}-{}-{}",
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

fn command() -> Command {
    let mut c = Command::new(bin());
    c.env("VOXIDE_CONFIG", "/dev/null");
    c
}

fn run(args: &[&str]) -> (bool, String, String) {
    let out = command().args(args).output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn card_commands_create_list_import_extract_and_validate() {
    let dir = temp_dir("card");
    let card = dir.join("card.mcd");
    let card_s = card.to_str().unwrap();

    let (ok, out, err) = run(&["card", "new", card_s]);
    assert!(ok, "{out}{err}");
    assert_eq!(std::fs::metadata(&card).unwrap().len() as usize, 131072);
    let (ok, out, err) = run(&["card", "list", card_s]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("formatted PS1 memory card"));

    // Build a valid world payload through the library.
    let mut p = voxide_pc::save::Player::new_at(5 * 64 + 32, 40 * 64, 7 * 64 + 32);
    p.stock.slots[0] = voxide_pc::inventory::ItemStack::new(2, 33); // dirt
    p.hotbar_sync();
    let mut ws = voxide_pc::save::WorldSave::new(p, 0, 8, 8);
    ws.name = *b"CLI TEST";
    ws.edits.record(0, 5, 39, 7, voxide_pc::STONE);
    ws.signs.set(2, b"HELLO CARD");
    let payload = voxide_pc::save::serialize(&ws);
    let payload_path = dir.join("world.voxs");
    std::fs::write(&payload_path, &payload).unwrap();

    let (ok, out, err) = run(&["save", "inspect", payload_path.to_str().unwrap()]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("CLI TEST"), "{out}");
    assert!(out.contains("edits: 1"), "{out}");

    let (ok, out, err) = run(&[
        "save",
        "import-card",
        card_s,
        "1",
        payload_path.to_str().unwrap(),
    ]);
    assert!(ok, "{out}{err}");
    let (ok, out, err) = run(&["card", "list", card_s]);
    assert!(ok, "{out}{err}");
    assert!(out.contains("BESLES-00000VOXIDE01"), "{out}");

    // Extract through both the high-level and card-level commands.
    let out1 = dir.join("slot1.voxs");
    let (ok, out, err) = run(&[
        "save",
        "extract-card",
        card_s,
        "1",
        out1.to_str().unwrap(),
    ]);
    assert!(ok, "{out}{err}");
    assert_eq!(std::fs::read(&out1).unwrap(), payload);

    let out2 = dir.join("slot1b.voxs");
    let (ok, out, err) = run(&[
        "card",
        "extract",
        card_s,
        "BESLES-00000VOXIDE01",
        out2.to_str().unwrap(),
    ]);
    assert!(ok, "{out}{err}");
    assert_eq!(std::fs::read(&out2).unwrap(), payload);

    // The card image stays a valid BIOS filesystem and loads back.
    let mut cf = voxide_pc::card::CardFile::open(&card).unwrap();
    cf.validate().unwrap();
    let loaded = voxide_pc::save::load_world(&mut cf, 0).unwrap();
    assert_eq!(loaded.name, *b"CLI TEST");
    assert_eq!(loaded.edits.len(), 1);
    assert_eq!(loaded.signs.get(2), Some(&b"HELLO CARD"[..]));
    assert_eq!(loaded.player.stock.slots[0].item, 2);
    assert_eq!(loaded.player.stock.slots[0].count, 33);

    // card import of a raw payload also works and rejects garbage.
    let card2 = dir.join("card2.mcd");
    let card2_s = card2.to_str().unwrap();
    let (ok, out, err) = run(&[
        "card",
        "import",
        card2_s,
        "BESLES-00000VOXIDE02",
        payload_path.to_str().unwrap(),
    ]);
    assert!(ok, "{out}{err}");
    let mut cf2 = voxide_pc::card::CardFile::open(&card2).unwrap();
    cf2.validate().unwrap();
    assert_eq!(voxide_pc::save::load_world(&mut cf2, 1).unwrap().name, *b"CLI TEST");

    let garbage = dir.join("garbage.bin");
    std::fs::write(&garbage, b"not a save").unwrap();
    let (ok, _, err) = run(&[
        "save",
        "import-card",
        card2_s,
        "2",
        garbage.to_str().unwrap(),
    ]);
    assert!(!ok);
    assert!(err.contains("not a readable VoXide world payload"), "{err}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_sized_card_is_rejected_cleanly() {
    let dir = temp_dir("badcard");
    let card = dir.join("bad.mcd");
    std::fs::write(&card, vec![0u8; 100]).unwrap();
    let (ok, _, err) = run(&["card", "list", card.to_str().unwrap()]);
    assert!(!ok);
    assert!(err.contains("must be exactly 131072 bytes"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn editor_bin() -> &'static str {
    env!("CARGO_BIN_EXE_voxide-map-editor")
}

fn run_bin(bin: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(bin)
        .env("VOXIDE_CONFIG", "/dev/null")
        .args(args)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn map_editor_paints_saves_and_loads_a_card_world() {
    let dir = temp_dir("editor");
    let card = dir.join("map.mcd");
    let payload = dir.join("map.voxs");
    let card_s = card.to_str().unwrap();
    let payload_s = payload.to_str().unwrap();
    let (ok, out, err) = run_bin(
        editor_bin(),
        &[
            "--card",
            card_s,
            "--seed",
            "0",
            "--name",
            "EDITOR",
            "--paint",
            "10,10,STONE",
            "--paint",
            "12,10,LUMISTONE",
            "--save",
            "--payload",
            payload_s,
        ],
    );
    assert!(ok, "{out}{err}");
    assert!(out.contains("SAVED SLOT 01"), "{out}");
    assert_eq!(std::fs::metadata(&card).unwrap().len() as usize, 131072);

    let payload_bytes = std::fs::read(&payload).unwrap();
    let mut cf = voxide_pc::card::CardFile::open(&card).unwrap();
    cf.validate().unwrap();
    let ws = voxide_pc::save::load_world(&mut cf, 0).unwrap();
    assert_eq!(voxide_pc::save::clean_name_str(&ws.name), "EDITOR");
    assert_eq!(ws.edits.len(), 2);
    let mut pws = voxide_pc::save::load_payload_file(&payload).unwrap();
    assert_eq!(pws.edits.len(), 2);
    assert_eq!(pws.dragon_slain, false);
    // The save is a normal VOXS v19 payload and loads back into the editor's
    // card image under the expected PS1 filename.
    let list = cf.list().unwrap();
    assert!(list.iter().any(|e| e.name() == "BESLES-00000VOXIDE01"));
    // Load it headlessly in the editor to exercise the load path too.
    let shot = dir.join("loaded.ppm");
    let (ok, out, err) = run_bin(
        editor_bin(),
        &[
            "--card",
            card_s,
            "--load-slot",
            "1",
            "--shot",
            shot.to_str().unwrap(),
            "--frames",
            "1",
        ],
    );
    assert!(ok, "{out}{err}");
    assert!(shot.exists());
    let _ = pws.dragon_slain;
}
