//! Build a large, realistic flat-world city that fills the 4096-box edit store.
//!
//! A 15x15 grid of 12x12 plots separated by 4-wide stone streets, with detailed
//! houses (corner posts, base course, body, doorway and lintel, floor, roof),
//! parks with trees/fountains, and outer street trees. Stops cleanly before a
//! building would not fit, then fills leftover room with small trees.
//!
//! Usage: cargo run --release --example huge_city -- OUT_DIR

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
                assert!(ws.edits.record(0, x, y, z, b), "edit store ran out at ({x},{y},{z})");
            }
        }
    }
}

fn pavement(ws: &mut WorldSave, x0: i32, z0: i32, x1: i32, z1: i32, b: u8) {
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
    post: u8,
) {
    let (x1, z1) = (x0 + w - 1, z0 + d - 1);
    let top = 4 + h - 1;
    pavement(ws, x0, z0, x1, z1, floor);
    // Four corner posts, then walls between them (non-overlapping boxes).
    put_box(ws, x0, 4, z0, x0, top, z0, post);
    put_box(ws, x1, 4, z0, x1, top, z0, post);
    put_box(ws, x0, 4, z1, x0, top, z1, post);
    put_box(ws, x1, 4, z1, x1, top, z1, post);
    // Base course at y=4 and body from y=5 to the top.
    if h > 1 {
        let base = COBBLE;
        put_box(ws, x0 + 1, 4, z0, x1 - 1, 4, z0, base);
        put_box(ws, x0, 4, z0 + 1, x0, 4, z1 - 1, base);
        put_box(ws, x1, 4, z0 + 1, x1, 4, z1 - 1, base);
        // Front base split around the 2-block doorway.
        let door = x0 + (w - 2) / 2;
        put_box(ws, x0 + 1, 4, z1, door - 1, 4, z1, base);
        put_box(ws, door + 2, 4, z1, x1 - 1, 4, z1, base);
        let body0 = 5;
        let body1 = top;
        if body0 <= body1 {
            put_box(ws, x0 + 1, body0, z0, x1 - 1, body1, z0, wall);
            put_box(ws, x0, body0, z0 + 1, x0, body1, z1 - 1, wall);
            put_box(ws, x1, body0, z0 + 1, x1, body1, z1 - 1, wall);
            put_box(ws, x0 + 1, body0, z1, door - 1, body1, z1, wall);
            put_box(ws, door + 2, body0, z1, x1 - 1, body1, z1, wall);
            if body1 >= 7 {
                put_box(ws, door, 7, z1, door + 1, body1, z1, wall);
            }
        }
    }
    // Roof slab over the whole footprint.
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
        .unwrap_or_else(|| std::env::temp_dir().join("voxide-huge-city"));
    std::fs::create_dir_all(&out).unwrap();

    let p = Player::new_at(0 * 64 + 32, 4 * 64, 0 * 64 + 32);
    let mut ws = WorldSave::new(p, 1234, 0, 0);
    ws.name = *b"HUGCITY1";
    ws.flags = 7; // creative | flat | peaceful
    ws.day = 6000;
    ws.save_seq = 1;

    // 15x15 plots (12 blocks each) with 4-wide streets: total 236x236,
    // spanning all 16x16 chunk slots around the spawn.
    let first = -118;
    let street0 = first + 12;
    // Vertical streets own the intersections; horizontal streets are recorded
    // only between them so same-block road boxes do not overlap and fragment.
    for k in 0..14i32 {
        let s = street0 + k * 16;
        pavement(&mut ws, s, first, s + 3, first + 235, STONE);
    }
    for k in 0..14i32 {
        let s = street0 + k * 16;
        // Start of this horizontal street: outer edge / plot interval.
        let mut x0 = first;
        for v in 0..14i32 {
            let vs = street0 + v * 16;
            pavement(&mut ws, x0, s, vs - 1, s + 3, STONE);
            x0 = vs + 4;
        }
        pavement(&mut ws, x0, s, first + 235, s + 3, STONE);
    }

    let wall_mats = [COBBLE, BRICK, PLANK, WOOL];
    let roof_mats = [BRICK, PLANK, COBBLE];
    let floor_mats = [STONE, COBBLE, PLANK];
    let post_mats = [WOOD, STONE, COBBLE, BRICK];
    let mut buildings = 0usize;
    let mut parks = 0usize;
    let mut stop_at = (0i32, 0i32);
    let mut stopped = false;

    'city: for j in 0..15i32 {
        for i in 0..15i32 {
            let ox = first + i * 16;
            let oz = first + j * 16;
            if (i % 5 == 2 && j % 5 == 2) {
                if ws.edits.room() < 14 {
                    stop_at = (i, j);
                    stopped = true;
                    break 'city;
                }
                // Small park: stone path, fountain plinth, four trees.
                pavement(&mut ws, ox + 3, oz + 3, ox + 8, oz + 8, STONE);
                put_box(&mut ws, ox + 5, 4, oz + 5, ox + 6, 5, oz + 6, COBBLE);
                put_box(&mut ws, ox + 5, 6, oz + 5, ox + 6, 6, oz + 6, STONE);
                tree(&mut ws, ox + 2, oz + 2, 4);
                tree(&mut ws, ox + 9, oz + 2, 4);
                tree(&mut ws, ox + 2, oz + 9, 4);
                tree(&mut ws, ox + 9, oz + 9, 4);
                parks += 1;
                continue;
            }
            if ws.edits.room() < 24 {
                stop_at = (i, j);
                stopped = true;
                break 'city;
            }
            let size = match (i + j) % 3 {
                0 => 10,
                1 => 8,
                _ => 6,
            };
            let margin = (12 - size) / 2;
            let h = 5 + ((i * 3 + j * 5) % 5);
            house(
                &mut ws,
                ox + margin,
                oz + margin,
                size,
                size,
                h,
                wall_mats[((i * 2 + j) % 4) as usize],
                roof_mats[((i + j * 2) % 3) as usize],
                floor_mats[((i * 3 + j) % 3) as usize],
                post_mats[((i + j * 3) % 4) as usize],
            );
            buildings += 1;
        }
    }
    let _ = stopped;

    // Fill any leftover slots with small trees in the unbuilt plots at the
    // edge of the city, rather than leaving a partially built house.
    let mut extra_trees = 0usize;
    let mut cursor = stop_at.0 + stop_at.1 * 15;
    while ws.edits.room() >= 1 && cursor < 15 * 15 {
        let i = cursor % 15;
        let j = cursor / 15;
        let ox = first + i * 16;
        let oz = first + j * 16;
        if ws.edits.room() >= 2 {
            tree(&mut ws, ox + 5, oz + 5, 4);
            extra_trees += 1;
        } else {
            put_box(&mut ws, ox + 5, 4, oz + 5, ox + 5, 8, oz + 5, WOOD);
            extra_trees += 1;
        }
        cursor += 1;
    }

    let mut cells = 0usize;
    ws.edits.for_each(|_, _, _, _, _| cells += 1);
    let payload = save::serialize(&ws);
    std::fs::write(out.join("huge-city.voxs"), &payload).unwrap();

    let card_path = out.join("huge-city.mcd");
    let _ = std::fs::remove_file(&card_path);
    card::create_blank_card(&card_path).unwrap();
    let mut card = CardFile::open(&card_path).unwrap();
    let outcome = save::save_world(&mut card, &mut ws, Some(0), false);
    assert!(matches!(outcome, save::Outcome::Saved));
    card.validate().unwrap();
    let back = save::load_world(&mut card, 0).unwrap();
    println!(
        "huge-city: {} buildings, {} parks, {} extra trees, {} boxes ({} after reload), {} cells, {} chunks, room={}, payload={} B, card={}",
        buildings,
        parks,
        extra_trees,
        ws.edits.len(),
        back.edits.len(),
        cells,
        ws.edits.chunks(),
        ws.edits.room(),
        payload.len(),
        card_path.display()
    );
}
