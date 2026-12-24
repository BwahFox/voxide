//! "Sky Citadel": a showcase save on the Sky Islands world type.
//!
//! Usage: cargo run --release --example sky_citadel -- OUT_CARD OUT_VOXS
//! Optional extra args: SX SY SZ YAW DAY (to render another viewpoint).
//!
//! Seed 0, Sky Islands mode (creative + peaceful + sky). A compact brick
//! citadel with white battlements, four corner towers, a gatehouse and a
//! dark-roofed keep sits on a levelled terrace on the main floating island;
//! a short fenced bridge leads east to an observatory on the neighbouring
//! island. Terrain comes from the real generator, so the save only stores
//! the citadel's edits.

use voxide_pc::card::CardFile;
use voxide_pc::edits::{Edits, CARD_MAX};
use voxide_pc::save::{self, Chest, Outcome, Player, WorldSave};
use voxide_pc::terrain;
use voxide_pc::world::World;
use voxide_pc::*;

const SEED: i32 = 0;

// 27x27 main terrace around the flat plateau near (-80, 86).
const MX0: i32 = -93;
const MX1: i32 = -67;
const MZ0: i32 = 73;
const MZ1: i32 = 99;
// 17x17 satellite terrace on the neighbouring island, just below the bridge.
const SX0: i32 = -36;
const SX1: i32 = -20;
const SZ0: i32 = 80;
const SZ1: i32 = 96;
const OX: i32 = -28;
const OZ: i32 = 86;
// Fenced bridge east from the main terrace to the observatory terrace.
const BX0: i32 = -67;
const BX1: i32 = -36;
const BZ0: i32 = 80;
const BZ1: i32 = 84;
// South processional approach from the spawn to the main terrace.
const AX0: i32 = -86;
const AX1: i32 = -74;
const AZ0: i32 = 100;
const AZ1: i32 = 118;

struct Gen {
    ed: Edits,
    signs: Vec<(u8, [u8; 64])>,
    chests: Vec<Chest>,
    base: i32,
}

impl Gen {
    fn b(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, k: u8) {
        if x0 > x1 || y0 > y1 || z0 > z1 {
            return;
        }
        assert!(
            self.ed.record_box(0, x0, y0, z0, x1, y1, z1, k),
            "edit store full at ({x0},{y0},{z0})..({x1},{y1},{z1})"
        );
    }
    fn p(&mut self, x: i32, y: i32, z: i32, k: u8) {
        self.b(x, y, z, x, y, z, k);
    }
    fn lamp(&mut self, x: i32, z: i32) {
        let b = self.base;
        self.b(x, b, z, x, b + 2, z, WOOD);
        self.p(x, b + 3, z, LUMISTONE);
    }
    fn sign(&mut self, x: i32, y: i32, z: i32, lines: [&str; 4]) {
        let slot = self.signs.len() as u8;
        assert!(slot < 16, "too many signs");
        let mut t = [b' '; 64];
        for (row, l) in lines.iter().enumerate() {
            assert!(l.len() <= 16, "{l}");
            let at = row * 16 + (16 - l.len()) / 2;
            t[at..at + l.len()].copy_from_slice(l.as_bytes());
        }
        self.signs.push((slot, t));
        self.p(x, y, z, bstate::sign(slot));
    }
    fn chest(&mut self, x: i32, y: i32, z: i32, loot: &[(u8, u16)]) {
        let mut c = Chest::blank();
        c.x = x;
        c.y = y;
        c.z = z;
        for &(k, n) in loot {
            let mut left = n;
            let max = voxide_pc::inventory::item_max_stack(k) as u16;
            let mut idx = 0usize;
            while left > 0 && idx < voxide_pc::inventory::CHEST_SLOTS {
                if c.slots[idx].is_empty() && max > 0 {
                    let take = left.min(max) as u8;
                    c.slots[idx] = voxide_pc::inventory::ItemStack::new(k, take);
                    left -= take as u16;
                }
                idx += 1;
            }
        }
        self.chests.push(c);
        self.p(x, y, z, CHEST);
    }

    /// Clear generated trees/plants above a terrace only where no edit
    /// already decides the cell, so building records are never split.
    fn clear_veg(&mut self, world: &World, x0: i32, x1: i32, z0: i32, z1: i32) {
        let y0 = self.base;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let mut y = y0;
                while y < 64 {
                    let dirty =
                        world.get(0, x, y, z) != AIR && self.ed.get(0, x, y, z).is_none();
                    if dirty {
                        let start = y;
                        while y + 1 < 64
                            && world.get(0, x, y + 1, z) != AIR
                            && self.ed.get(0, x, y + 1, z).is_none()
                        {
                            y += 1;
                        }
                        self.b(x, start, z, x, y, z, AIR);
                    }
                    y += 1;
                }
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let card_out = args.get(1).expect("OUT_CARD");
    let voxs_out = args.get(2).expect("OUT_VOXS");

    mode::reset();
    mode::set_sky(true);

    // Terrain-driven terrace height: highest generated top over the islands.
    let mut max_h = 0i32;
    let mut min_h = i32::MAX;
    for &(x0, x1, z0, z1) in &[
        (MX0, MX1, MZ0, MZ1),
        (SX0, SX1, SZ0, SZ1),
        (BX0, BX1, BZ0, BZ1),
    ] {
        for z in z0..=z1 {
            for x in x0..=x1 {
                let h = terrain::height_at(SEED, x, z);
                if h == 1 {
                    continue;
                }
                max_h = max_h.max(h);
                min_h = min_h.min(h);
            }
        }
    }
    let floor_y = max_h; // top block layer of the terraces
    let base = floor_y + 1; // first block above the floor: feet/walls start here
    let mut g = Gen {
        ed: Edits::new(),
        signs: Vec::new(),
        chests: Vec::new(),
        base,
    };

    // Terraces: cobble foundation down into the island, smooth stone top.
    let foot_bottom = (min_h - 2).min(floor_y - 4);
    for &(x0, x1, z0, z1) in &[(MX0, MX1, MZ0, MZ1), (SX0, SX1, SZ0, SZ1)] {
        g.b(x0, foot_bottom, z0, x1, floor_y - 1, z1, COBBLE);
        g.b(x0, floor_y, z0, x1, floor_y, z1, STONE);
    }

    // --- Outer curtain wall (19x19) with corner towers -------------------
    // 5x5 corner towers reaching the terrace corners.
    for &(cx, cz) in &[(-89, 77), (-71, 77), (-89, 95), (-71, 95)] {
        let (x0, x1, z0, z1) = (cx - 2, cx + 2, cz - 2, cz + 2);
        g.b(x0, base, z0, x1, base + 1, z1, COBBLE);
        g.b(x0, base + 2, z0, x1, base + 5, z1, BRICK);
        // arrow-slit windows on each face
        g.b(cx, base + 3, z0, cx, base + 4, z0, GLASS);
        g.b(cx, base + 3, z1, cx, base + 4, z1, GLASS);
        g.b(x0, base + 3, cz, x0, base + 4, cz, GLASS);
        g.b(x1, base + 3, cz, x1, base + 4, cz, GLASS);
        // brick step roof and a glowing finial
        g.b(x0, base + 6, z0, x1, base + 6, z1, WOOL);
        g.b(x0, base + 7, z0, x1, base + 7, z1, OBSIDIAN);
        g.b(x0 + 1, base + 8, z0 + 1, x1 - 1, base + 8, z1 - 1, OBSIDIAN);
        g.p(cx, base + 9, cz, LUMISTONE);
    }

    fn wall_x(g: &mut Gen, xa: i32, xb: i32, za: i32, zb: i32) {
        let b = g.base;
        g.b(xa, b, za, xb, b + 1, zb, COBBLE);
        g.b(xa, b + 2, za, xb, b + 4, zb, BRICK);
        let mut x = xa;
        while x <= xb {
            let e = (x + 1).min(xb);
            g.b(x, b + 5, za, e, b + 6, zb, WOOL);
            x += 4;
        }
    }
    fn wall_z(g: &mut Gen, za: i32, zb: i32, xa: i32, xb: i32) {
        let b = g.base;
        g.b(xa, b, za, xb, b + 1, zb, COBBLE);
        g.b(xa, b + 2, za, xb, b + 4, zb, BRICK);
        let mut z = za;
        while z <= zb {
            let e = (z + 1).min(zb);
            g.b(xa, b + 5, z, xb, b + 6, e, WOOL);
            z += 4;
        }
    }
    // North wall, south wall sides (gatehouse fills the middle), west wall,
    // and east wall split around the east gate opening z80..84.
    wall_x(&mut g, -86, -74, 77, 78);
    wall_x(&mut g, -86, -84, 94, 95);
    wall_x(&mut g, -76, -74, 94, 95);
    wall_z(&mut g, 80, 92, -89, -88);
    wall_z(&mut g, 85, 92, -72, -71);
    // East gate lintel (opening z80..84, base..base+4).
    g.b(-72, base + 5, 80, -71, base + 6, 84, COBBLE);

    // --- South gatehouse (7 wide, passage x -81..-79) --------------------
    // Low enough that the keep spire reads above it from the approach.
    for &(x0, x1) in &[(-83, -82), (-78, -77)] {
        g.b(x0, base, 94, x1, base + 1, 98, COBBLE);
        g.b(x0, base + 2, 94, x1, base + 4, 98, BRICK);
    }
    g.b(-81, base + 4, 94, -79, base + 4, 98, BRICK);
    g.p(-82, base + 2, 98, LUMISTONE);
    g.p(-78, base + 2, 98, LUMISTONE);
    g.sign(
        -80,
        base + 4,
        98,
        ["SKY CITADEL", "ABOVE THE CLOUDS", "BUILT IN THE SKY", "SKY ISLANDS"],
    );

    // --- Central keep (11x11) --------------------------------------------
    let (kx0, kx1, kz0, kz1) = (-85, -75, 81, 91);
    let kt = base + 6; // top of the keep walls
    // North wall.
    g.b(kx0, base, kz0, kx1, base + 1, kz0 + 1, COBBLE);
    g.b(kx0, base + 2, kz0, kx1, kt, kz0 + 1, BRICK);
    // West/east walls between north and south.
    g.b(kx0, base, kz0 + 2, kx0 + 1, base + 1, kz1 - 2, COBBLE);
    g.b(kx0, base + 2, kz0 + 2, kx0 + 1, kt, kz1 - 2, BRICK);
    g.b(kx1 - 1, base, kz0 + 2, kx1, base + 1, kz1 - 2, COBBLE);
    g.b(kx1 - 1, base + 2, kz0 + 2, kx1, kt, kz1 - 2, BRICK);
    // South wall with a 3-wide doorway x -81..-79, height 4.
    g.b(kx0, base, kz1 - 1, -82, base + 1, kz1, COBBLE);
    g.b(kx0, base + 2, kz1 - 1, -82, kt, kz1, BRICK);
    g.b(-78, base, kz1 - 1, kx1, base + 1, kz1, COBBLE);
    g.b(-78, base + 2, kz1 - 1, kx1, kt, kz1, BRICK);
    g.b(-81, base + 4, kz1 - 1, -79, kt, kz1, BRICK);
    // Window band through the wall thickness.
    let wy = base + 3;
    for &wx in &[-83, -77] {
        g.b(wx, wy, kz0, wx + 1, wy + 1, kz0 + 1, GLASS);
    }
    for &wx in &[-84, -76] {
        g.b(wx, wy, kz1 - 1, wx + 1, wy + 1, kz1, GLASS);
    }
    g.b(kx0, wy, 84, kx0 + 1, wy + 1, 86, GLASS);
    g.b(kx1 - 1, wy, 84, kx1, wy + 1, 86, GLASS);
    // Dark roof slab and a central lantern spire.
    g.b(kx0, kt + 1, kz0, kx1, kt + 1, kz1, OBSIDIAN);
    g.b(kx0 + 1, kt + 2, kz0 + 1, kx0 + 1, kt + 2, kz1 - 1, COBBLE);
    g.b(kx1 - 1, kt + 2, kz0 + 1, kx1 - 1, kt + 2, kz1 - 1, COBBLE);
    g.b(kx0 + 1, kt + 2, kz0 + 1, kx1 - 1, kt + 2, kz0 + 1, COBBLE);
    g.b(kx0 + 1, kt + 2, kz1 - 1, kx1 - 1, kt + 2, kz1 - 1, COBBLE);
    let (tx0, tx1, tz0, tz1) = (-83, -77, 83, 89);
    g.b(tx0, kt + 2, tz0, tx1, kt + 3, tz1, BRICK);
    g.b(tx0, kt + 4, tz0, tx1, kt + 4, tz1, GLASS);
    g.b(tx0 - 1, kt + 5, tz0 - 1, tx1 + 1, kt + 5, tz1 + 1, OBSIDIAN);
    g.p(-80, kt + 5, 86, LUMISTONE);

    // --- East sky bridge --------------------------------------------------
    g.b(BX0, floor_y, BZ0, BX1, floor_y, BZ1, COBBLE);
    for &px in &[-61i32, -55, -49, -43] {
        g.b(px, floor_y - 6, 81, px + 1, floor_y - 1, 83, COBBLE);
    }
    for &pz in &[BZ0, BZ1] {
        g.b(BX0, base, pz, BX1, base, pz, FENCE);
    }

    // --- South processional approach -------------------------------------
    g.b(AX0, floor_y, AZ0, AX1, floor_y, AZ1, COBBLE);
    for &pz in &[105i32, 112, 119] {
        g.b(-81, floor_y - 6, pz, -79, floor_y - 1, pz + 1, COBBLE);
    }
    for &px in &[AX0, AX1] {
        g.b(px, base, AZ0, px, base, AZ1, FENCE);
    }

    // --- Satellite observatory -------------------------------------------
    // 9x9 tower centred (OX, OZ): cobble base, wool lower wall, glass
    // observation gallery, brick dome roof.
    let (ox0, ox1, oz0, oz1) = (OX - 4, OX + 4, OZ - 4, OZ + 4);
    let bands: [(i32, i32, u8); 4] = [
        (base, base + 1, COBBLE),
        (base + 2, base + 3, WOOL),
        (base + 4, base + 6, GLASS),
        (base + 7, base + 8, BRICK),
    ];
    for &(y0, y1, k) in &bands {
        g.b(ox0, y0, oz0, ox1, y1, oz0 + 1, k);
        g.b(ox0, y0, oz1 - 1, ox1, y1, oz1, k);
        g.b(ox0, y0, oz0 + 2, ox0 + 1, y1, oz1 - 2, k);
        g.b(ox1 - 1, y0, oz0 + 2, ox1, y1, oz1 - 2, k);
    }
    // North doorway facing the bridge: x -30..-26, y44..47.
    g.b(OX - 2, base, oz0, OX + 2, base + 3, oz0 + 1, AIR);
    // Stepped dark roof.
    g.b(ox0, base + 9, oz0, ox1, base + 9, oz1, OBSIDIAN);
    g.b(ox0 + 1, base + 10, oz0 + 1, ox1 - 1, base + 10, oz1 - 1, OBSIDIAN);
    g.b(ox0 + 2, base + 11, oz0 + 2, ox1 - 2, base + 11, oz1 - 2, OBSIDIAN);
    g.b(ox0 + 3, base + 12, oz0 + 3, ox1 - 3, base + 12, oz1 - 3, OBSIDIAN);
    g.p(OX, base + 13, OZ, LUMISTONE);

    // --- Paths, courtyard lamps, signs and loot --------------------------
    // Brick roads on the stone terraces.
    g.b(-81, floor_y, 80, -79, floor_y, 118, BRICK); // keep -> south gate -> approach
    g.b(-74, floor_y, 81, -31, floor_y, 83, BRICK); // keep -> east gate -> observatory
    // Courtyard lamps at the keep corners.
    for &(lx, lz) in &[(-88, 80), (-73, 80), (-88, 93), (-73, 93)] {
        g.lamp(lx, lz);
    }
    // Low glowing corner markers on the satellite terrace.
    for &(lx, lz) in &[(-35, 80), (-20, 80), (-35, 95), (-20, 95)] {
        g.p(lx, base, lz, LUMISTONE);
    }
    g.sign(OX + 3, base, 80, ["STARWATCH", "OBSERVATORY", "EAST WING", "SKY ISLANDS"]);
    g.chest(
        -80,
        base,
        87,
        &[(DIAMOND_ORE, 12), (GOLD_ORE, 16), (IRON_ORE, 24), (LUMISTONE, 16), (GLASS, 32)],
    );
    g.chest(OX, base, OZ + 2, &[(OBSIDIAN, 8), (DIAMOND_ORE, 7), (BREAD, 12), (ARROW, 32)]);

    // Remove generated trees/plants above the terraces where nothing built.
    let empty = Edits::new();
    let mut world = World::new(SEED, 0);
    let (cx0, cx1) = (
        floor_div(MX0.min(SX0).min(AX0), 16) - 1,
        floor_div(MX1.max(SX1).max(AX1), 16) + 1,
    );
    let (cz0, cz1) = (
        floor_div(MZ0.min(SZ0).min(AZ0), 16) - 1,
        floor_div(MZ1.max(SZ1).max(AZ1), 16) + 1,
    );
    for cz in cz0..=cz1 {
        for cx in cx0..=cx1 {
            world.ensure_chunk(cx, cz, &empty);
        }
    }
    g.clear_veg(&world, MX0, MX1, MZ0, MZ1);
    g.clear_veg(&world, SX0, SX1, SZ0, SZ1);
    g.clear_veg(&world, BX0, BX1, BZ0, BZ1);
    g.clear_veg(&world, AX0, AX1, AZ0, AZ1);

    // Settle greedy merges into the layout a loaded save uses.
    let mut buf = vec![0u8; CARD_MAX];
    let n = g.ed.write_packed(&mut buf);
    let mut settled = Edits::new();
    assert_eq!(settled.read_packed(&buf[..n], |b| b), Some(n));

    // Start on the south approach looking north (-Z) at the citadel.
    let mut start = [-80, base, 114, 2048, 18000];
    if args.len() == 8 {
        for (slot, a) in start.iter_mut().zip(&args[3..]) {
            *slot = a.parse().expect("integer");
        }
    }
    let [sx, sy, sz, yaw, day] = start;
    let mut player = Player::new_at(sx * 64 + 32, sy * 64, sz * 64 + 32);
    player.yaw = yaw as u16;
    player.xp = 4000;
    for class in [TOOL_PICK, TOOL_AXE, TOOL_SHOVEL, TOOL_SWORD] {
        let _ = player.inv_give(voxide_pc::inventory::tool_item(class, 4), 1);
    }
    for slot in 0..4 {
        player.stock.armor[slot] = voxide_pc::inventory::ItemStack::with_durability(
            armor_item(1, slot),
            1,
            ARMOR_DUR[1][slot],
        );
    }
    for (k, num) in [
        (WOOL, 64),
        (STONE, 64),
        (COBBLE, 64),
        (BRICK, 64),
        (PLANK, 64),
        (GLASS, 64),
        (LUMISTONE, 64),
        (FENCE, 64),
        (WOOD, 64),
        (CRAFT_TABLE, 8),
    ] {
        player.inv_give(k, num);
    }
    player.stock.set_selected(3); // diamond sword
    player.hotbar_sync();

    let mut ws = WorldSave::new(player, SEED, sx, sz);
    ws.name = *b"SKYCITDL";
    // creative | peaceful | Sky Islands
    ws.flags = mode::FLAG_CREATIVE | mode::FLAG_PEACEFUL | mode::FLAG_SKY;
    ws.day = day as u32;
    ws.respawn_bx = sx;
    ws.respawn_bz = sz;
    ws.edits = settled;
    for (slot, text) in &g.signs {
        ws.signs.set(*slot, text);
    }
    ws.chests = g.chests;
    let cells = {
        let mut c = 0usize;
        ws.edits.for_each(|_, _, _, _, _| c += 1);
        c
    };

    let payload = save::serialize(&ws);
    std::fs::write(voxs_out, &payload).expect("write voxs");
    let _ = std::fs::remove_file(card_out);
    let mut card = CardFile::open(card_out).unwrap();
    card.format().unwrap();
    assert_eq!(save::save_world(&mut card, &mut ws, Some(0), false), Outcome::Saved);
    let back = save::load_world(&mut card, 0).unwrap();
    assert_eq!(back.edits.len(), ws.edits.len());
    assert_eq!(back.chests.len(), ws.chests.len());
    println!(
        "sky-citadel: base={base} floor={floor_y} terrain=[{min_h}..{max_h}] records={} chunks={} cells={} payload={} B card={}",
        ws.edits.len(),
        ws.edits.chunks(),
        cells,
        payload.len(),
        card_out
    );
}
