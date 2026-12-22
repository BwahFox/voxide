//! Generate synthetic worst-case VOXS v21 saves for edit-box testing.
//!
//! Usage: cargo run --release --example worst_saves -- OUT_DIR

use std::path::{Path, PathBuf};
use voxide_pc::card::{self, CardFile};
use voxide_pc::edits::{CAP, CARD_MAX};
use voxide_pc::save::{self, Player, WorldSave};
use voxide_pc::{PLANK, STONE};

fn base_world(name: &[u8; 8], seed: i32, px: i32, pz: i32) -> WorldSave {
    let p = Player::new_at(px * 64 + 32, 50 * 64, pz * 64 + 32);
    let mut ws = WorldSave::new(p, seed, px, pz);
    ws.name = *name;
    ws.day = 6000;
    ws.save_seq = 1;
    ws
}

fn put_box(ws: &mut WorldSave, dim: u8, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, b: u8) {
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                assert!(ws.edits.record(dim, x, y, z, b), "edit store ran out at ({x},{y},{z})");
            }
        }
    }
}

fn write_case(dir: &Path, stem: &str, ws: &mut WorldSave, checks: impl FnOnce(&WorldSave)) {
    let payload = save::serialize(ws);
    checks(ws);
    std::fs::write(dir.join(format!("{stem}.voxs")), &payload).unwrap();

    let card_path = dir.join(format!("{stem}.mcd"));
    let _ = std::fs::remove_file(&card_path);
    card::create_blank_card(&card_path).unwrap();
    let mut card = CardFile::open(&card_path).unwrap();
    let outcome = save::save_world(&mut card, ws, Some(0), false);
    assert!(matches!(outcome, save::Outcome::Saved), "{stem}: card save failed");
    card.validate().unwrap();
    let back = save::load_world(&mut card, 0).unwrap();
    assert_eq!(back.edits.len(), ws.edits.len(), "{stem}: edit records");
    println!(
        "{stem}: payload={} B, edits={} records, chunks={}, card={}",
        payload.len(),
        ws.edits.len(),
        ws.edits.chunks(),
        card_path.display()
    );
    let _ = payload;
}

fn main() {
    let out = std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        std::env::temp_dir().join("voxide-worst-saves")
    });
    std::fs::create_dir_all(&out).unwrap();
    println!("writing worst-case saves to {}", out.display());

    // 1. 4096 unmergeable single cells: a 3D checkerboard inside one chunk.
    // Fills every record slot with no compression, the slowest point-query
    // shape for the box store.
    let mut w1 = base_world(b"FULL4096", 1, 8, 8);
    for y in 40..56 {
        for z in 16..32 {
            for x in 16..32 {
                let b = if (x + y + z) & 1 == 0 { STONE } else { PLANK };
                assert!(w1.edits.record(0, x, y, z, b));
            }
        }
    }
    write_case(&out, "full-store-checkerboard", &mut w1, |ws| {
        assert_eq!(ws.edits.len(), CAP);
        assert_eq!(ws.edits.chunks(), 1);
    });

    // 2. Worst-case packed size: 256 chunk headers plus 4096 two-cell boxes
    // that are not x-runs, so every record takes the full 5-byte box form.
    let mut w2 = base_world(b"CARDMAX2", 2, 8, 8);
    for cz in -8..8 {
        for cx in -8..8 {
            for lz in 0..4 {
                for lx in 0..4 {
                    let b = if (lx + lz) & 1 == 0 { STONE } else { PLANK };
                    let x = cx * 16 + lx;
                    let z = cz * 16 + lz;
                    assert!(w2.edits.record(0, x, 10, z, b));
                    assert!(w2.edits.record(0, x, 11, z, b));
                }
            }
        }
    }
    write_case(&out, "worst-card-two-cell-boxes", &mut w2, |ws| {
        assert_eq!(ws.edits.len(), CAP);
        assert_eq!(ws.edits.chunks(), 256);
        let mut buf = vec![0u8; CARD_MAX];
        assert_eq!(ws.edits.write_packed(&mut buf), CARD_MAX);
    });

    // 3. Maximum represented cells behind a full 4096-box store: 256 chunks
    // each tiled by 16 disjoint 4x4x64 boxes (four stone, twelve plank
    // checkerboard tiles), 4,194,304 edited cells in all. This is the worst
    // replay cost a boxed save can hand a chunk load and a full chunk mesh.
    let mut w3 = base_world(b"MAXCITY1", 3, 0, 0);
    for cz in -8..8 {
        for cx in -8..8 {
            for bz in 0..4 {
                for bx in 0..4 {
                    let b = if (bx + bz) & 1 == 0 { STONE } else { PLANK };
                    let x0 = cx * 16 + bx * 4;
                    let z0 = cz * 16 + bz * 4;
                    put_box(&mut w3, 0, x0, 0, z0, x0 + 3, 63, z0 + 3, b);
                }
            }
        }
    }
    write_case(&out, "max-cells-four-million", &mut w3, |ws| {
        assert_eq!(ws.edits.len(), CAP);
        assert_eq!(ws.edits.chunks(), 256);
        let mut buf = vec![0u8; CARD_MAX];
        assert_eq!(ws.edits.write_packed(&mut buf), CARD_MAX);
        let mut cells = 0usize;
        ws.edits.for_each(|_, _, _, _, _| cells += 1);
        assert_eq!(cells, 4_194_304);
    });

    // Also verify a single card can hold all three saves at slots 1..3.
    let all_path = out.join("all-worst-saves.mcd");
    let _ = std::fs::remove_file(&all_path);
    card::create_blank_card(&all_path).unwrap();
    let mut all = CardFile::open(&all_path).unwrap();
    for (slot, mut ws) in [
        (0u8, w1),
        (1u8, w2),
        (2u8, w3),
    ] {
        assert!(matches!(
            save::save_world(&mut all, &mut ws, Some(slot), false),
            save::Outcome::Saved
        ));
    }
    all.validate().unwrap();
    println!("combined card: {}", all_path.display());
}
