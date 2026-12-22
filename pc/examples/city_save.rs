//! Build a small normal city save for edit-box testing.
//!
//! Flat creative peaceful world, 4x4 plots of houses around a street grid,
//! a small park and a tower. Every wall/floor/roof/road is a normal cuboid
//! edit, so the save demonstrates box compression on realistic geometry.
//!
//! Usage: cargo run --release --example city_save -- OUT_DIR

use std::path::PathBuf;
use voxide_pc::card::{self, CardFile};
use voxide_pc::save::{self, Player, WorldSave};
use voxide_pc::{BRICK, COBBLE, DIRT, LEAVES, PLANK, STONE, WOOD, WOOL};

fn put_box(ws: &mut WorldSave, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, b: u8) {
    if x0 > x1 || y0 > y1 || z0 > z1 {
        return;
    }
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                assert!(
                    ws.edits.record(0, x, y, z, b),
                    "edit store ran out at ({x},{y},{z})"
                );
            }
        }
    }
}

fn floor_box(ws: &mut WorldSave, x0: i32, z0: i32, x1: i32, z1: i32, b: u8) {
    // Flat world grass is at y=3; replace it with the floor/pavement block.
    put_box(ws, x0, 3, z0, x1, 3, z1, b);
}

fn house(
    ws: &mut WorldSave,
    x0: i32,
    z0: i32,
    w: i32,
    d: i32,
    h: i32,
    wall: u8,
    roof: u8,
    floor: u8,
) {
    let (x1, z1) = (x0 + w - 1, z0 + d - 1);
    let top = 4 + h - 1;
    floor_box(ws, x0, z0, x1, z1, floor);
    // Back and side walls, then the front with a two-block doorway.
    put_box(ws, x0, 4, z0, x1, top, z0, wall);
    put_box(ws, x0, 4, z0 + 1, x0, top, z1 - 1, wall);
    put_box(ws, x1, 4, z0 + 1, x1, top, z1 - 1, wall);
    let door = x0 + (w - 2) / 2;
    put_box(ws, x0, 4, z1, door - 1, top, z1, wall);
    put_box(ws, door + 2, 4, z1, x1, top, z1, wall);
    if h > 3 {
        put_box(ws, door, 7, z1, door + 1, top, z1, wall);
    }
    // Flat roof, one block thick, over the whole footprint.
    put_box(ws, x0, 4 + h, z0, x1, 4 + h, z1, roof);
}

fn tree(ws: &mut WorldSave, x: i32, z: i32, base_y: i32) {
    put_box(ws, x, base_y, z, x, base_y + 4, z, WOOD);
    put_box(ws, x - 2, base_y + 4, z - 2, x + 2, base_y + 6, z + 2, LEAVES);
}

fn main() {
    let out = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("voxide-city"));
    std::fs::create_dir_all(&out).unwrap();

    // Flat world: grass sits at y=3, ground surface at y=4.
    let p = Player::new_at(0 * 64 + 32, 4 * 64, 0 * 64 + 32);
    let mut ws = WorldSave::new(p, 1234, 0, 0);
    ws.name = *b"CITYTEST";
    ws.flags = 7; // creative | flat | peaceful
    ws.day = 6000;
    ws.save_seq = 1;

    // 4x4 plots, 12 blocks each, separated by 4-wide stone streets.
    // Plot origins: -30, -14, 2, 18; city spans -30..29.
    let streets = [-18, -2, 14];
    for s in streets {
        // Vertical and horizontal streets crossing the whole grid.
        floor_box(&mut ws, s, -30, s + 3, 29, STONE);
        floor_box(&mut ws, -30, s, 29, s + 3, STONE);
    }

    let wall_mats = [COBBLE, BRICK, PLANK, WOOL];
    let roof_mats = [BRICK, PLANK, COBBLE];
    let floor_mats = [STONE, COBBLE, PLANK];
    let mut buildings = 0usize;

    for j in 0..4i32 {
        for i in 0..4i32 {
            let ox = -30 + i * 16;
            let oz = -30 + j * 16;
            if i == 1 && j == 1 {
                // Small park with a cobble path, a fountain plinth and trees.
                floor_box(&mut ws, ox + 2, oz + 2, ox + 9, oz + 9, STONE);
                put_box(&mut ws, ox + 5, 4, oz + 5, ox + 6, 5, oz + 6, COBBLE);
                put_box(&mut ws, ox + 5, 6, oz + 5, ox + 6, 6, oz + 6, STONE);
                tree(&mut ws, ox + 2, oz + 2, 4);
                tree(&mut ws, ox + 9, oz + 2, 4);
                tree(&mut ws, ox + 2, oz + 9, 4);
                tree(&mut ws, ox + 9, oz + 9, 4);
                continue;
            }
            if i == 2 && j == 2 {
                // The tower: a tall narrow brick building by the spawn corner.
                house(&mut ws, ox + 2, oz + 2, 8, 8, 16, BRICK, PLANK, STONE);
                buildings += 1;
                continue;
            }
            let size = match (i + j) % 3 {
                0 => 10,
                1 => 8,
                _ => 6,
            };
            let margin = (12 - size) / 2;
            let x0 = ox + margin;
            let z0 = oz + margin;
            let h = 5 + ((i * 3 + j * 5) % 5);
            house(
                &mut ws,
                x0,
                z0,
                size,
                size,
                h,
                wall_mats[((i * 2 + j) % 4) as usize],
                roof_mats[((i + j * 2) % 3) as usize],
                floor_mats[((i * 3 + j) % 3) as usize],
            );
            buildings += 1;
        }
    }

    // A little square outside the plots: a dirt path and a couple more trees.
    floor_box(&mut ws, -30, -34, 29, -32, DIRT);
    tree(&mut ws, -6, -32, 4);
    tree(&mut ws, 6, -32, 4);

    let mut cells = 0usize;
    ws.edits.for_each(|_, _, _, _, _| cells += 1);
    let payload = save::serialize(&ws);
    std::fs::write(out.join("city-demo.voxs"), &payload).unwrap();

    let card_path = out.join("city-demo.mcd");
    let _ = std::fs::remove_file(&card_path);
    card::create_blank_card(&card_path).unwrap();
    let mut card = CardFile::open(&card_path).unwrap();
    let outcome = save::save_world(&mut card, &mut ws, Some(0), false);
    assert!(matches!(outcome, save::Outcome::Saved));
    card.validate().unwrap();
    let back = save::load_world(&mut card, 0).unwrap();
    assert!(back.edits.len() <= ws.edits.len());
    println!(
        "city-demo: {} buildings, {} boxes ({} after reload), {} cells, {} chunks, payload={} B, card={}",
        buildings,
        ws.edits.len(),
        back.edits.len(),
        cells,
        ws.edits.chunks(),
        payload.len(),
        card_path.display()
    );
}
