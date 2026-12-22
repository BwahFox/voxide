//! Generate a large, detailed flat-world castle save for capacity stress tests.
//!
//! Curtain walls with window bands and crenellations, six towers, gatehouse,
//! central keep with spire, 88 town houses and two 45-degree diagonal avenues.
//! Exercises box and v23 diagonal-line records inside the 4,096-record store.
//!
//! Usage: cargo run --release --example castle -- OUT_CARD [HOUSES]
use std::fs;
use voxide_pc::card::CardFile;
use voxide_pc::edits::{Edits, CAP as EDIT_CAP};
use voxide_pc::save::{self, Outcome, Player, WorldSave};
use voxide_pc::*;

const BASE: i32 = 4;

struct Gen {
    ed: Edits,
    fails: usize,
    boxes: usize,
}

impl Gen {
    fn b(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, blk: u8) {
        if x0 > x1 || y0 > y1 || z0 > z1 {
            return;
        }
        // One record can span at most 128 blocks on a horizontal axis.
        if x1 - x0 > 127 {
            self.b(x0, y0, z0, x0 + 127, y1, z1, blk);
            self.b(x0 + 128, y0, z0, x1, y1, z1, blk);
            return;
        }
        if z1 - z0 > 127 {
            self.b(x0, y0, z0, x1, y1, z0 + 127, blk);
            self.b(x0, y0, z0 + 128, x1, y1, z1, blk);
            return;
        }
        if self.ed.record_box(0, x0, y0, z0, x1, y1, z1, blk) {
            self.boxes += 1;
        } else {
            self.fails += 1;
            if self.fails <= 20 {
                eprintln!("FAIL box ({x0},{y0},{z0})..({x1},{y1},{z1}) blk={blk} len={}", self.ed.len());
            }
        }
    }

    fn strip_x_window(
        &mut self,
        xa: i32,
        xb: i32,
        z0: i32,
        z1: i32,
        y0: i32,
        y1: i32,
        body: u8,
        glass: u8,
    ) {
        let mut x = xa;
        while x <= xb {
            let blen = (xb - x + 1).min(6);
            self.b(x, y0, z0, x + blen - 1, y1, z1, body);
            x += blen;
            if x <= xb {
                let glen = (xb - x + 1).min(2);
                self.b(x, y0, z0, x + glen - 1, y1, z1, glass);
                x += glen;
            }
        }
    }

    fn strip_z_window(
        &mut self,
        za: i32,
        zb: i32,
        x0: i32,
        x1: i32,
        y0: i32,
        y1: i32,
        body: u8,
        glass: u8,
    ) {
        let mut z = za;
        while z <= zb {
            let blen = (zb - z + 1).min(6);
            self.b(x0, y0, z, x1, y1, z + blen - 1, body);
            z += blen;
            if z <= zb {
                let glen = (zb - z + 1).min(2);
                self.b(x0, y0, z, x1, y1, z + glen - 1, glass);
                z += glen;
            }
        }
    }

    fn merlons_x(&mut self, xa: i32, xb: i32, z0: i32, z1: i32, y0: i32, y1: i32, blk: u8) {
        let mut x = xa;
        while x <= xb {
            let len = (xb - x + 1).min(2);
            self.b(x, y0, z0, x + len - 1, y1, z1, blk);
            x += 4;
        }
    }

    fn merlons_z(&mut self, za: i32, zb: i32, x0: i32, x1: i32, y0: i32, y1: i32, blk: u8) {
        let mut z = za;
        while z <= zb {
            let len = (zb - z + 1).min(2);
            self.b(x0, y0, z, x1, y1, z + len - 1, blk);
            z += 4;
        }
    }

    // A windowed side occupying xa..=xb, z0..=z1 from base..=top (inclusive).
    // The last 3 rows are crenellations; walls stop at top-3.
    fn side_x(
        &mut self,
        xa: i32,
        xb: i32,
        z0: i32,
        z1: i32,
        base: i32,
        top: i32,
        body: u8,
        glass: u8,
        trim: u8,
    ) {
        let wall_end = top - 3;
        self.b(xa, base, z0, xb, base + 1, z1, trim);
        let mut y = base + 2;
        while y + 2 <= wall_end {
            self.strip_x_window(xa, xb, z0, z1, y, y + 2, body, glass);
            y += 3;
            if y + 1 <= wall_end {
                self.b(xa, y, z0, xb, y + 1, z1, body);
                y += 2;
            }
        }
        if y <= wall_end {
            self.b(xa, y, z0, xb, wall_end, z1, body);
        }
        self.merlons_x(xa, xb, z0, z1, top - 2, top, trim);
    }

    fn side_z(
        &mut self,
        za: i32,
        zb: i32,
        x0: i32,
        x1: i32,
        base: i32,
        top: i32,
        body: u8,
        glass: u8,
        trim: u8,
    ) {
        let wall_end = top - 3;
        self.b(x0, base, za, x1, base + 1, zb, trim);
        let mut y = base + 2;
        while y + 2 <= wall_end {
            self.strip_z_window(za, zb, x0, x1, y, y + 2, body, glass);
            y += 3;
            if y + 1 <= wall_end {
                self.b(x0, y, za, x1, y + 1, zb, body);
                y += 2;
            }
        }
        if y <= wall_end {
            self.b(x0, y, za, x1, wall_end, zb, body);
        }
        self.merlons_z(za, zb, x0, x1, top - 2, top, trim);
    }

    fn ring(
        &mut self,
        x0: i32,
        z0: i32,
        x1: i32,
        z1: i32,
        t: i32,
        base: i32,
        top: i32,
        body: u8,
        glass: u8,
        trim: u8,
    ) {
        self.side_x(x0, x1, z0, z0 + t - 1, base, top, body, glass, trim);
        self.side_x(x0, x1, z1 - t + 1, z1, base, top, body, glass, trim);
        self.side_z(z0 + t, z1 - t, x0, x0 + t - 1, base, top, body, glass, trim);
        self.side_z(z0 + t, z1 - t, x1 - t + 1, x1, base, top, body, glass, trim);
    }

    fn tower(&mut self, cx: i32, cz: i32, half: i32, base: i32, top: i32, body: u8, glass: u8, trim: u8) {
        let x0 = cx - half;
        let x1 = cx + half;
        let z0 = cz - half;
        let z1 = cz + half;
        let t = 2;
        // Solid plinth, then a hollow windowed shaft with trim bands.
        self.b(x0, base, z0, x1, base + 2, z1, trim);
        self.side_x(x0, x1, z0, z0 + t - 1, base + 3, top, body, glass, trim);
        self.side_x(x0, x1, z1 - t + 1, z1, base + 3, top, body, glass, trim);
        self.side_z(z0 + t, z1 - t, x0, x0 + t - 1, base + 3, top, body, glass, trim);
        self.side_z(z0 + t, z1 - t, x1 - t + 1, x1, base + 3, top, body, glass, trim);
    }

    fn house(&mut self, x0: i32, z0: i32, w: i32, d: i32, wall: u8, roof: u8, glass: u8, trim: u8) {
        let x1 = x0 + w - 1;
        let z1 = z0 + d - 1;
        // Foundation floor, then hollow walls with a window band.
        self.b(x0, BASE, z0, x1, BASE + 1, z1, trim);
        let yb = BASE + 2; // 6
        // north/south walls along X
        for (za, zb) in [(z0, z0), (z1, z1)] {
            self.b(x0, yb, za, x1, yb, zb, wall);
            self.strip_x_window(x0, x1, za, zb, yb + 1, yb + 3, wall, glass);
            self.b(x0, yb + 4, za, x1, yb + 6, zb, wall);
        }
        // west/east walls along Z, between the X walls
        for (xa, xb) in [(x0, x0), (x1, x1)] {
            self.b(xa, yb, z0 + 1, xb, yb, z1 - 1, wall);
            self.strip_z_window(z0 + 1, z1 - 1, xa, xb, yb + 1, yb + 3, wall, glass);
            self.b(xa, yb + 4, z0 + 1, xb, yb + 6, z1 - 1, wall);
        }
        // Overhanging stepped roof and a chimney.
        let yr = yb + 7; // 13
        self.b(x0 - 1, yr, z0 - 1, x1 + 1, yr, z1 + 1, roof);
        if w > 6 && d > 6 {
            self.b(x0 + 2, yr + 1, z0 + 2, x1 - 2, yr + 1, z1 - 2, roof);
        }
        self.b(x0 + 3, yr + 2, z0 + 2, x0 + 4, yr + 5, z0 + 3, trim);
    }
}

fn count_cells(ed: &Edits) -> usize {
    let mut n = 0usize;
    ed.for_each(|_, _, _, _, _| n += 1);
    n
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "/tmp/opencode/castle.mcd".into());
    let target_houses: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(88);

    let mut g = Gen {
        ed: Edits::new(),
        fails: 0,
        boxes: 0,
    };
    let body = BRICK;
    let stone = STONE;
    let glass = GLASS;
    let trim = COBBLE;
    let roof = PLANK;

    let s0 = g.ed.len();
    // Outer curtain walls: north split around the gatehouse, south/west/east full.
    let wall_top = 21;
    g.side_x(-87, -19, -96, -94, BASE, wall_top, body, glass, trim);
    g.side_x(19, 87, -96, -94, BASE, wall_top, body, glass, trim);
    g.side_x(-87, 87, 94, 96, BASE, wall_top, body, glass, trim);
    g.side_z(-87, 87, -96, -94, BASE, wall_top, body, glass, trim);
    g.side_z(-87, 87, 94, 96, BASE, wall_top, body, glass, trim);
    let s_wall = g.ed.len() - s0;
    let s1 = g.ed.len();

    // Four corner towers and the two gatehouse towers.
    for (cx, cz) in [(-96, -96), (96, -96), (-96, 96), (96, 96)] {
        g.tower(cx, cz, 8, BASE, 38, body, glass, trim);
    }
    g.tower(-13, -95, 5, BASE, 36, body, glass, trim);
    g.tower(13, -95, 5, BASE, 36, body, glass, trim);
    let s_towers = g.ed.len() - s1;

    // Gatehouse room bridging the passage above the gate.
    let s2 = g.ed.len();
    g.b(-7, 13, -100, 7, 21, -90, body);
    g.strip_x_window(-7, 7, -100, -100, 14, 16, body, glass);
    g.strip_x_window(-7, 7, -90, -90, 14, 16, body, glass);
    g.b(-7, 22, -100, 7, 24, -90, trim);
    g.merlons_x(-7, 7, -100, -100, 25, 28, trim);
    g.merlons_x(-7, 7, -90, -90, 25, 28, trim);
    // dark timber portcullis frame posts either side of the gate opening
    g.b(-7, BASE, -96, -6, 12, -94, WOOD);
    g.b(6, BASE, -96, 7, 12, -94, WOOD);
    let s_gate = g.ed.len() - s2;

    let s3 = g.ed.len();
    // Central keep with interior floor plates, battlemented roof and spire.
    let kx0 = -26;
    let kz0 = -8;
    let kx1 = 26;
    let kz1 = 44;
    let keep_top = 44;
    g.ring(kx0, kz0, kx1, kz1, 3, BASE, keep_top, body, glass, trim);
    for y in [16, 26, 36] {
        g.b(kx0 + 3, y, kz0 + 3, kx1 - 3, y, kz1 - 3, PLANK);
    }
    // Keep roof deck and central spire tower.
    g.b(kx0 + 3, keep_top - 2, kz0 + 3, kx1 - 3, keep_top - 2, kz1 - 3, roof);
    g.tower(0, 18, 4, keep_top - 1, 62, body, glass, trim);
    g.b(0, 62, 18, 0, 62, 18, LUMISTONE);
    let s_keep = g.ed.len() - s3;

    // Town houses inside the curtain wall: two columns per side of the keep.
    let s4 = g.ed.len();
    let mut built = 0usize;
    let rows = [
        -84, -69, -54, -39, -24, -9, 6, 21, 36, 51, 66, 81,
    ];
    let mut sites: [(i32, i32); 88] = [(0, 0); 88];
    let mut nsite = 0usize;
    for &z0 in &rows {
        for &x0 in &[-85, -64, -43, 28, 49, 70] {
            sites[nsite] = (x0, z0);
            nsite += 1;
        }
    }
    // Two extra houses in the north bailey and two in the south bailey.
    for &z0 in &[-84, -69, -54, -39, -24] {
        for &x0 in &[-22, 6] {
            sites[nsite] = (x0, z0);
            nsite += 1;
        }
    }
    for &z0 in &[51, 66, 81] {
        for &x0 in &[-22, 6] {
            sites[nsite] = (x0, z0);
            nsite += 1;
        }
    }
    for &(x0, z0) in sites.iter().take(nsite) {
        if built >= target_houses {
            break;
        }
        let glass_h = if (built & 1) == 0 { glass } else { LUMISTONE };
        let wall_h = if (built % 3) == 0 { stone } else { body };
        g.house(x0, z0, 16, 10, wall_h, roof, glass_h, trim);
        built += 1;
    }
    let s_houses = g.ed.len() - s4;

    // Two true 45-degree diagonal processional avenues outside the north
    // gate (one record each when consecutive cells grow a diagonal line).
    let s5 = g.ed.len();
    let mut k = 0i32;
    while k < 64 {
        let _ = g.ed.record(0, -2 - k, 3, -112 - k, BRICK);
        let _ = g.ed.record(0, 2 + k, 3, -112 - k, BRICK);
        k += 1;
    }
    let s_diag = g.ed.len() - s5;

    let cells = count_cells(&g.ed);
    let records = g.ed.len();
    let chunks = g.ed.chunks();

    let mut ws = WorldSave::new(Player::new_at(0, BASE * 64, -112 * 64), 0, 0, 0);
    ws.name = *b"CASTLE  ";
    ws.flags = 2; // flat world
    ws.day = 18000;
    ws.edits = g.ed;
    let payload = save::serialize(&ws);
    fs::write("/tmp/opencode/castle.voxs", &payload).unwrap();

    let _ = fs::remove_file(&out);
    let mut card = CardFile::open(&out).unwrap();
    card.format().unwrap();
    let outcome = save::save_world(&mut card, &mut ws, Some(0), false);
    println!("save outcome: {}", match outcome { Outcome::Saved => "Saved", _ => "FAILED" });

    println!("castle stress test: {} records / {} ({} free), {} cells, {} home chunks", records, EDIT_CAP, EDIT_CAP - records, cells, chunks);
    println!("  boxes inserted: {}  failures: {}", g.boxes, g.fails);
    println!("  sections: walls={} towers={} gatehouse={} keep={} houses={} diagonal={}", s_wall, s_towers, s_gate, s_keep, s_houses, s_diag);
    println!("  built houses: {}", built);
    println!("  payload bytes: {} (V{}), card: {}", payload.len(), save::VERSION, out);
    if let Ok(entries) = card.list() {
        for e in entries {
            let name = std::str::from_utf8(&e.name[..e.name_len as usize]).unwrap_or("?");
            if name.contains("VOXIDE01") {
                println!("  memory-card file: {} blocks ({} B card space)", e.blocks, e.blocks as usize * 8192);
            }
        }
    }
    // round-trip verification
    let mut check = CardFile::open(&out).unwrap();
    let back = save::load_world(&mut check, 0).expect("load castle");
    println!("  reloaded: {} records, {} cells, name={}", back.edits.len(), count_cells(&back.edits), save::clean_name_str(&back.name));
}


