//! Generate a roomy castle-town flat-world save for capacity stress tests.
//!
//! A walled town around a central keep: curtain walls with nine towers and a
//! north gatehouse, paved streets and a market plaza, 33 generously spaced town
//! houses with stepped roofs and chimneys, 6 houses in an outer hamlet along
//! the diagonal avenues, plus trees/lamps/stalls/gardens/sheds in the yards.
//! Runs a packed-card compaction pass and grows the town until the loaded save
//! has a comfortable reserve of free edits (about 150).
//!
//! Usage: cargo run --release --example castle -- OUT_CARD

use std::fs;
use voxide_pc::card::CardFile;
use voxide_pc::edits::{Edits, CAP as EDIT_CAP, CARD_MAX};
use voxide_pc::save::{self, Outcome, Player, WorldSave};
use voxide_pc::*;

const BASE: i32 = 4;
const WALL_TOP: i32 = 24;
const RESERVE: usize = 150;

const FRONT_N: u8 = 0;
const FRONT_S: u8 = 1;
const FRONT_E: u8 = 2;
const FRONT_W: u8 = 3;

/// Round-trip the edit store through its packed card encoding so greedy
/// adjacent-shape merges settle into the same compact layout a loaded save uses.
fn compact(ed: &mut Edits) {
    let mut buf = vec![0u8; CARD_MAX];
    let n = ed.write_packed(&mut buf);
    let mut next = Edits::new();
    assert_eq!(next.read_packed(&buf[..n], |v| v), Some(n));
    *ed = next;
}

struct Gen {
    ed: Edits,
    fails: usize,
    boxes: usize,
}

impl Gen {
    fn room(&self) -> usize {
        self.ed.room()
    }
    fn chunks(&self) -> usize {
        self.ed.chunks()
    }
    /// Place an axis-aligned box, splitting it to the 128-block horizontal
    /// extent limit of one edit record.
    fn b(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, blk: u8) -> bool {
        if x0 > x1 || y0 > y1 || z0 > z1 {
            return true;
        }
        if x1 - x0 > 127 {
            let a = self.b(x0, y0, z0, x0 + 127, y1, z1, blk);
            let b = self.b(x0 + 128, y0, z0, x1, y1, z1, blk);
            return a && b;
        }
        if z1 - z0 > 127 {
            let a = self.b(x0, y0, z0, x1, y1, z0 + 127, blk);
            let b = self.b(x0, y0, z0 + 128, x1, y1, z1, blk);
            return a && b;
        }
        if self.ed.record_box(0, x0, y0, z0, x1, y1, z1, blk) {
            self.boxes += 1;
            true
        } else {
            self.fails += 1;
            false
        }
    }
    fn pave(&mut self, x0: i32, z0: i32, x1: i32, z1: i32, blk: u8) {
        self.b(x0, 3, z0, x1, 3, z1, blk);
    }
    fn tree(&mut self, x: i32, z: i32) {
        self.b(x, BASE, z, x, BASE + 2, z, WOOD);
        self.b(x - 2, BASE + 3, z - 2, x + 2, BASE + 6, z + 2, LEAVES);
    }
    fn lamp(&mut self, x: i32, z: i32) {
        self.b(x, BASE, z, x, BASE + 3, z, WOOD);
        self.b(x, BASE + 4, z, x, BASE + 4, z, LUMISTONE);
    }
    fn fence_x(&mut self, xa: i32, xb: i32, z: i32) {
        self.b(xa, BASE, z, xb, BASE, z, FENCE);
    }
    fn fence_z(&mut self, za: i32, zb: i32, x: i32) {
        self.b(x, BASE, za, x, BASE, zb, FENCE);
    }
    fn stall(&mut self, x0: i32, z0: i32, x1: i32, z1: i32, cloth: u8) {
        self.b(x0 + 1, BASE, z0, x1 - 1, BASE + 1, z1, PLANK);
        for &(px, pz) in &[(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
            self.b(px, BASE, pz, px, BASE + 3, pz, WOOD);
        }
        self.b(x0, BASE + 4, z0, x1, BASE + 4, z1, cloth);
    }

    fn strip_x_window(
        &mut self,
        xa: i32, xb: i32, z0: i32, z1: i32,
        y0: i32, y1: i32, body: u8, glass: u8,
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
        za: i32, zb: i32, x0: i32, x1: i32,
        y0: i32, y1: i32, body: u8, glass: u8,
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
    fn wall_x(&mut self, xa: i32, xb: i32, z: i32, y0: i32, y1: i32, body: u8, glass: u8, win: bool) {
        if xa > xb {
            return;
        }
        if win {
            self.strip_x_window(xa, xb, z, z, y0, y1, body, glass);
        } else {
            self.b(xa, y0, z, xb, y1, z, body);
        }
    }
    fn wall_z(&mut self, za: i32, zb: i32, x: i32, y0: i32, y1: i32, body: u8, glass: u8, win: bool) {
        if za > zb {
            return;
        }
        if win {
            self.strip_z_window(za, zb, x, x, y0, y1, body, glass);
        } else {
            self.b(x, y0, za, x, y1, zb, body);
        }
    }

    /// One side of a wall/keep/tower: trim base, windowed body, crenellations.
    fn side_x(
        &mut self, xa: i32, xb: i32, z0: i32, z1: i32,
        base: i32, top: i32, body: u8, glass: u8, trim: u8,
    ) {
        let wall_end = top - 3;
        self.b(xa, base, z0, xb, base + 1, z1, trim);
        let mut y = base + 2;
        while y + 2 <= wall_end {
            self.strip_x_window(xa, xb, z0, z1, y, y + 2, body, glass);
            y += 3;
            if y + 4 <= wall_end {
                self.b(xa, y, z0, xb, y + 4, z1, body);
                y += 5;
            } else {
                break;
            }
        }
        if y <= wall_end {
            self.b(xa, y, z0, xb, wall_end, z1, body);
        }
        self.merlons_x(xa, xb, z0, z1, top - 2, top, trim);
    }
    fn side_z(
        &mut self, za: i32, zb: i32, x0: i32, x1: i32,
        base: i32, top: i32, body: u8, glass: u8, trim: u8,
    ) {
        let wall_end = top - 3;
        self.b(x0, base, za, x1, base + 1, zb, trim);
        let mut y = base + 2;
        while y + 2 <= wall_end {
            self.strip_z_window(za, zb, x0, x1, y, y + 2, body, glass);
            y += 3;
            if y + 4 <= wall_end {
                self.b(x0, y, za, x1, y + 4, zb, body);
                y += 5;
            } else {
                break;
            }
        }
        if y <= wall_end {
            self.b(x0, y, za, x1, wall_end, zb, body);
        }
        self.merlons_z(za, zb, x0, x1, top - 2, top, trim);
    }
    fn merlons_x(&mut self, xa: i32, xb: i32, z0: i32, z1: i32, y0: i32, y1: i32, blk: u8) {
        let mut x = xa;
        while x <= xb {
            let len = (xb - x + 1).min(2);
            self.b(x, y0, z0, x + len - 1, y1, z1, blk);
            x += 6;
        }
    }
    fn merlons_z(&mut self, za: i32, zb: i32, x0: i32, x1: i32, y0: i32, y1: i32, blk: u8) {
        let mut z = za;
        while z <= zb {
            let len = (zb - z + 1).min(2);
            self.b(x0, y0, z, x1, y1, z + len - 1, blk);
            z += 6;
        }
    }
    fn ring(
        &mut self, x0: i32, z0: i32, x1: i32, z1: i32, t: i32,
        base: i32, top: i32, body: u8, glass: u8, trim: u8,
    ) {
        self.side_x(x0, x1, z0, z0 + t - 1, base, top, body, glass, trim);
        self.side_x(x0, x1, z1 - t + 1, z1, base, top, body, glass, trim);
        self.side_z(z0 + t, z1 - t, x0, x0 + t - 1, base, top, body, glass, trim);
        self.side_z(z0 + t, z1 - t, x1 - t + 1, x1, base, top, body, glass, trim);
    }
    fn tower(
        &mut self, cx: i32, cz: i32, half: i32,
        base: i32, top: i32, body: u8, glass: u8, trim: u8,
    ) {
        let x0 = cx - half;
        let x1 = cx + half;
        let z0 = cz - half;
        let z1 = cz + half;
        self.b(x0, base, z0, x1, base + 2, z1, trim);
        let y0 = base + 3;
        let y1 = top - 3;
        let t = 2;
        // Solid hollow shaft, then one arrow-slit row per face.
        self.b(x0, y0, z0, x1, y1, z0 + t - 1, body);
        self.b(x0, y0, z1 - t + 1, x1, y1, z1, body);
        self.b(x0, y0, z0 + t, x0 + t - 1, y1, z1 - t, body);
        self.b(x1 - t + 1, y0, z0 + t, x1, y1, z1 - t, body);
        let sy = (y0 + y1 - 1) / 2;
        if sy + 1 <= y1 {
            self.b(cx, sy, z0, cx, sy + 1, z0, glass);
            self.b(cx, sy, z1, cx, sy + 1, z1, glass);
            self.b(x0, sy, cz, x0, sy + 1, cz, glass);
            self.b(x1, sy, cz, x1, sy + 1, cz, glass);
        }
        self.merlons_x(x0, x1, z0, z0 + t - 1, top - 2, top, trim);
        self.merlons_x(x0, x1, z1 - t + 1, z1, top - 2, top, trim);
        self.merlons_z(z0 + t, z1 - t, x0, x0 + t - 1, top - 2, top, trim);
        self.merlons_z(z0 + t, z1 - t, x1 - t + 1, x1, top - 2, top, trim);
    }

    fn house(
        &mut self,
        x0: i32, z0: i32, w: i32, d: i32, h: i32, front: u8,
        wall: u8, roof: u8, floor: u8, trim: u8, glass: u8, chimney: bool,
    ) {
        let x1 = x0 + w - 1;
        let z1 = z0 + d - 1;
        let top = 5 + h - 1;
        let yr = top + 1;
        self.b(x0, BASE, z0, x1, BASE, z1, floor);
        for &(cx, cz) in &[(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
            self.b(cx, 5, cz, cx, top, cz, WOOD);
        }
        // Four perimeter walls, one block inside the corner posts.
        for side in 0..4u8 {
            let along_x = side < 2;
            let (a, b, fixed) = match side {
                0 => (x0 + 1, x1 - 1, z0),
                1 => (x0 + 1, x1 - 1, z1),
                2 => (z0 + 1, z1 - 1, x0),
                _ => (z0 + 1, z1 - 1, x1),
            };
            if a > b {
                continue;
            }
            let is_front = front == side;
            let (d0, d1) = if is_front {
                let len = b - a + 1;
                let d0 = a + (len - 2) / 2;
                (d0, d0 + 1)
            } else {
                (a, a - 1)
            };
            let put = |g: &mut Gen, xa: i32, xb: i32, y0: i32, y1: i32, blk: u8, win: bool| {
                if along_x {
                    g.wall_x(xa, xb, fixed, y0, y1, blk, glass, win);
                } else {
                    g.wall_z(xa, xb, fixed, y0, y1, blk, glass, win);
                }
            };
            if is_front {
                put(self, a, d0 - 1, 5, 5, trim, false);
                put(self, d1 + 1, b, 5, 5, trim, false);
                put(self, a, d0 - 1, 6, 6, wall, false);
                put(self, d1 + 1, b, 6, 6, wall, false);
            } else {
                put(self, a, b, 5, 5, trim, false);
                put(self, a, b, 6, 6, wall, false);
            }
            put(self, a, b, 7, 9, wall, true);
            if top >= 14 {
                put(self, a, b, 10, 11, wall, false);
                put(self, a, b, 12, 13, wall, true);
                put(self, a, b, 14, top, wall, false);
            } else if top >= 10 {
                put(self, a, b, 10, top, wall, false);
            }
            // Doorstep/path in front of the doorway.
            if is_front {
                match front {
                    FRONT_N => self.b(d0 - 1, 3, z0 - 2, d1 + 1, 3, z0 - 1, STONE),
                    FRONT_S => self.b(d0 - 1, 3, z1 + 1, d1 + 1, 3, z1 + 2, STONE),
                    FRONT_E => self.b(x1 + 1, 3, d0 - 1, x1 + 2, 3, d1 + 1, STONE),
                    _ => self.b(x0 - 2, 3, d0 - 1, x0 - 1, 3, d1 + 1, STONE),
                };
            }
        }
        // Stepped hip roof.
        self.b(x0 - 1, yr, z0 - 1, x1 + 1, yr, z1 + 1, roof);
        if w >= 8 && d >= 8 {
            self.b(x0, yr + 1, z0, x1, yr + 1, z1, roof);
            self.b(x0 + 1, yr + 2, z0 + 1, x1 - 1, yr + 2, z1 - 1, roof);
            if w >= 12 && d >= 12 {
                self.b(x0 + 2, yr + 3, z0 + 2, x1 - 2, yr + 3, z1 - 2, roof);
            }
        }
        if chimney {
            self.b(x0 + 2, yr, z0 + 2, x0 + 3, yr + 4, z0 + 3, COBBLE);
        }
    }
    fn shed(&mut self, x0: i32, z0: i32, w: i32, d: i32, wall: u8, roof: u8) {
        let x1 = x0 + w - 1;
        let z1 = z0 + d - 1;
        // Open doorway on the south face.
        let len = w - 2;
        let d0 = x0 + 1 + (len - 2) / 2;
        self.b(x0, BASE, z0, x1, BASE + 2, z0, wall);
        self.b(x0, BASE, z0 + 1, x0, BASE + 2, z1, wall);
        self.b(x1, BASE, z0 + 1, x1, BASE + 2, z1, wall);
        self.b(x0 + 1, BASE, z1, d0 - 1, BASE + 2, z1, wall);
        self.b(d0 + 2, BASE, z1, x1 - 1, BASE + 2, z1, wall);
        self.b(d0, BASE + 2, z1, d0 + 1, BASE + 2, z1, wall);
        self.b(x0 - 1, BASE + 3, z0 - 1, x1 + 1, BASE + 3, z1 + 1, roof);
        self.b(x0, BASE + 4, z0, x1, BASE + 4, z1, roof);
    }
}

fn mark(blocked: &mut Vec<(i32, i32, i32, i32)>, x0: i32, z0: i32, x1: i32, z1: i32) {
    blocked.push((x0, z0, x1, z1));
}

struct Lot {
    x0: i32,
    z0: i32,
    w: i32,
    d: i32,
    h: i32,
    front: u8,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).cloned().unwrap_or_else(|| "/tmp/opencode/castle.mcd".into());
    let mut g = Gen { ed: Edits::new(), fails: 0, boxes: 0 };

    let body = BRICK;
    let glass = GLASS;
    let trim = COBBLE;
    let roof = PLANK;

    // ---- Paving: streets and the central market plaza (flush with ground y=3).
    let s0 = g.ed.len();
    g.pave(-3, -109, 3, 3, STONE);             // main north-south street
    g.pave(-5, -116, 5, -110, COBBLE);         // gate passage
    g.pave(-109, -72, 109, -66, STONE);        // north cross street
    g.pave(-109, -28, 109, -22, STONE);        // mid cross street
    g.pave(-109, -4, 109, 3, STONE);           // plaza approach street
    g.pave(-109, 88, 109, 94, STONE);          // south street
    g.pave(-76, -109, -70, 109, STONE);        // west side street
    g.pave(70, -109, 76, 109, STONE);          // east side street
    g.pave(-69, 4, 69, 30, COBBLE);            // market plaza
    // Keep surround path.
    g.pave(-29, 31, 29, 32, COBBLE);
    g.pave(-29, 84, 29, 85, COBBLE);
    g.pave(-29, 33, -27, 83, COBBLE);
    g.pave(27, 33, 29, 83, COBBLE);
    let s_pave = g.ed.len() - s0;

    // ---- Curtain walls, corner/wall towers, gatehouse and the keep.
    let s1 = g.ed.len();
    let wtop = WALL_TOP;
    // North wall split around the gatehouse; gate towers occupy x -14..-6, 6..14.
    g.side_x(-112, -15, -112, -110, BASE, wtop, body, glass, trim);
    g.side_x(15, 112, -112, -110, BASE, wtop, body, glass, trim);
    g.side_x(-112, 112, 110, 112, BASE, wtop, body, glass, trim);
    g.side_z(-112, 112, -112, -110, BASE, wtop, body, glass, trim);
    g.side_z(-112, 112, 110, 112, BASE, wtop, body, glass, trim);
    let s_wall = g.ed.len() - s1;

    let s2 = g.ed.len();
    for &(cx, cz) in &[(-112, -112), (112, -112), (-112, 112), (112, 112)] {
        g.tower(cx, cz, 8, BASE, 40, body, glass, trim);
    }
    for &(cx, cz) in &[(-106, 0), (106, 0), (0, 106)] {
        g.tower(cx, cz, 6, BASE, 36, body, glass, trim);
    }
    // Gatehouse towers and the room bridging the gate passage.
    g.tower(-10, -111, 4, BASE, 32, body, glass, trim);
    g.tower(10, -111, 4, BASE, 32, body, glass, trim);
    g.b(-5, 17, -116, 5, 24, -106, body);
    g.strip_x_window(-5, 5, -116, -116, 18, 20, body, glass);
    g.strip_x_window(-5, 5, -106, -106, 18, 20, body, glass);
    g.b(-5, 25, -116, 5, 26, -106, trim);
    g.merlons_x(-5, 5, -116, -116, 27, 29, trim);
    g.merlons_x(-5, 5, -106, -106, 27, 29, trim);
    // Timber portcullis posts framing the gate.
    g.b(-5, BASE, -113, -4, 16, -111, WOOD);
    g.b(4, BASE, -113, 5, 16, -111, WOOD);
    let s_towers = g.ed.len() - s2;

    // Central keep: 53x53 ring with floors, roof deck and a spire tower.
    let s3 = g.ed.len();
    let kx0 = -26;
    let kz0 = 32;
    let kx1 = 26;
    let kz1 = 84;
    let keep_top = 46;
    g.ring(kx0, kz0, kx1, kz1, 3, BASE, keep_top, body, glass, trim);
    for y in [16, 28, 38] {
        g.b(kx0 + 3, y, kz0 + 3, kx1 - 3, y, kz1 - 3, PLANK);
    }
    g.b(kx0 + 3, keep_top - 4, kz0 + 3, kx1 - 3, keep_top - 4, kz1 - 3, roof);
    g.tower(0, 58, 5, keep_top - 4, 62, body, glass, trim);
    g.b(0, 62, 58, 0, 62, 58, LUMISTONE);
    let s_keep = g.ed.len() - s3;

    // ---- Plaza centrepiece and diagonal approaches.
    let s5 = g.ed.len();
    // Fountain basin in the plaza.
    g.b(-2, BASE, 15, 2, BASE, 19, WATER);
    g.b(-3, BASE, 14, 3, BASE, 14, COBBLE);
    g.b(-3, BASE, 20, 3, BASE, 20, COBBLE);
    g.b(-3, BASE, 15, -3, BASE, 19, COBBLE);
    g.b(3, BASE, 15, 3, BASE, 19, COBBLE);
    // Market stalls around the plaza edges.
    let cloths = [WOOL, PLANK, BRICK, WOOL];
    let stalls = [
        (-54, 7, -44, 11), (-54, 23, -44, 27),
        (44, 7, 54, 11), (44, 23, 54, 27),
        (-18, 5, -8, 9), (8, 5, 18, 9),
    ];
    for (i, &(x0, z0, x1, z1)) in stalls.iter().enumerate() {
        g.stall(x0, z0, x1, z1, cloths[i % cloths.len()]);
    }
    // Well at the west side of the plaza.
    g.b(-63, BASE, 22, -61, BASE + 1, 24, COBBLE);
    g.b(-62, BASE + 2, 23, -62, BASE + 2, 23, WATER);

    // Diagonal processional avenues outside the north gate (one record each).
    let mut k = 0i32;
    while k < 64 {
        if g.ed.record(0, -2 - k, 3, -112 - k, BRICK)
            && g.ed.record(0, 2 + k, 3, -112 - k, BRICK)
        {
        }
        k += 1;
    }
    let s_diag = g.ed.len() - s5;


    // ---- Houses: roomy lots with yards between them.
    let lots: &[Lot] = &[
        // North residential band, fronting the north cross street.
        Lot { x0: -105, z0: -95, w: 22, d: 12, h: 7, front: FRONT_S },
        Lot { x0: -66, z0: -93, w: 24, d: 12, h: 8, front: FRONT_S },
        Lot { x0: -30, z0: -94, w: 22, d: 12, h: 7, front: FRONT_S },
        Lot { x0: 12, z0: -95, w: 22, d: 12, h: 7, front: FRONT_S },
        Lot { x0: 42, z0: -93, w: 24, d: 12, h: 8, front: FRONT_S },
        Lot { x0: 85, z0: -94, w: 22, d: 12, h: 7, front: FRONT_S },
        // Second residential band, fronting the north cross street's south side.
        Lot { x0: -105, z0: -58, w: 22, d: 12, h: 7, front: FRONT_N },
        Lot { x0: -66, z0: -58, w: 22, d: 12, h: 8, front: FRONT_N },
        Lot { x0: -35, z0: -58, w: 24, d: 12, h: 7, front: FRONT_N },
        Lot { x0: 10, z0: -58, w: 24, d: 12, h: 8, front: FRONT_N },
        Lot { x0: 43, z0: -58, w: 22, d: 12, h: 7, front: FRONT_N },
        Lot { x0: 85, z0: -58, w: 22, d: 12, h: 7, front: FRONT_N },
        // Row of smaller cottages fronting the plaza approach street.
        Lot { x0: -102, z0: -17, w: 20, d: 9, h: 6, front: FRONT_S },
        Lot { x0: -64, z0: -17, w: 20, d: 10, h: 6, front: FRONT_S },
        Lot { x0: -28, z0: -16, w: 20, d: 9, h: 6, front: FRONT_S },
        Lot { x0: 12, z0: -17, w: 20, d: 9, h: 6, front: FRONT_S },
        Lot { x0: 45, z0: -16, w: 20, d: 10, h: 6, front: FRONT_S },
        Lot { x0: 83, z0: -17, w: 20, d: 9, h: 6, front: FRONT_S },
        // Townhouses on the outer flanks of the plaza, facing the side streets.
        Lot { x0: -95, z0: 6, w: 13, d: 20, h: 8, front: FRONT_E },
        Lot { x0: 83, z0: 6, w: 13, d: 20, h: 8, front: FRONT_W },
        // Keep-side rows, both sides, with a broad green between the rows.
        Lot { x0: -105, z0: 34, w: 22, d: 12, h: 8, front: FRONT_N },
        Lot { x0: -64, z0: 34, w: 28, d: 12, h: 9, front: FRONT_N },
        Lot { x0: 37, z0: 34, w: 28, d: 12, h: 9, front: FRONT_N },
        Lot { x0: 84, z0: 34, w: 22, d: 12, h: 8, front: FRONT_N },
        Lot { x0: -104, z0: 72, w: 20, d: 10, h: 7, front: FRONT_S },
        Lot { x0: -63, z0: 72, w: 25, d: 10, h: 8, front: FRONT_S },
        Lot { x0: 38, z0: 72, w: 25, d: 10, h: 8, front: FRONT_S },
        Lot { x0: 85, z0: 72, w: 20, d: 10, h: 7, front: FRONT_S },
        // South row fronting the south street.
        Lot { x0: -105, z0: 96, w: 22, d: 10, h: 7, front: FRONT_N },
        Lot { x0: -62, z0: 96, w: 24, d: 10, h: 7, front: FRONT_N },
        Lot { x0: -13, z0: 96, w: 28, d: 10, h: 9, front: FRONT_N },
        Lot { x0: 37, z0: 96, w: 24, d: 10, h: 7, front: FRONT_N },
        Lot { x0: 82, z0: 96, w: 22, d: 10, h: 7, front: FRONT_N },
    ];
    // Outer hamlet along the diagonal processional avenues outside the gate.
    let outer_lots: &[Lot] = &[
        Lot { x0: 28, z0: -123, w: 16, d: 10, h: 6, front: FRONT_W },
        Lot { x0: -43, z0: -123, w: 16, d: 10, h: 6, front: FRONT_E },
        Lot { x0: 32, z0: -138, w: 18, d: 10, h: 7, front: FRONT_W },
        Lot { x0: -50, z0: -138, w: 18, d: 10, h: 7, front: FRONT_E },
        Lot { x0: 61, z0: -168, w: 18, d: 10, h: 6, front: FRONT_W },
        Lot { x0: -79, z0: -168, w: 18, d: 10, h: 6, front: FRONT_E },
    ];
    let mut built_outer = 0usize;

    let wall_mats = [BRICK, STONE, COBBLE, PLANK];
    let roof_mats = [BRICK, PLANK, COBBLE];
    let floor_mats = [PLANK, STONE, COBBLE];
    let s4 = g.ed.len();
    let mut built = 0usize;
    for (i, lot) in lots.iter().enumerate() {
        if g.room() < RESERVE + 45 || g.chunks() >= 250 {
            eprintln!("stopping houses at {} (room={}, chunks={})", i, g.room(), g.chunks());
            break;
        }
        g.house(
            lot.x0, lot.z0, lot.w, lot.d, lot.h, lot.front,
            wall_mats[(i * 3 + 1) % wall_mats.len()],
            roof_mats[(i + 1) % roof_mats.len()],
            floor_mats[i % floor_mats.len()],
            trim,
            glass,
            i % 3 != 1,
        );
        built += 1;
    }
    let s_houses = g.ed.len() - s4;

    // ---- Town dressing: collision-checked yards, trees, lamps, gardens and sheds.
    let s6 = g.ed.len();
    let mut blocked: Vec<(i32, i32, i32, i32)> = Vec::new();
    // Streets and plaza (decorations stay off the paving).
    for &r in &[
        (-3, -109, 3, 3), (-5, -116, 5, -110),
        (-109, -72, 109, -66), (-109, -28, 109, -22),
        (-109, -4, 109, 3), (-109, 88, 109, 94),
        (-76, -109, -70, 109), (70, -109, 76, 109),
        (-69, 4, 69, 30),
        (-29, 31, 29, 32), (-29, 84, 29, 85),
        (-29, 33, -27, 83), (27, 33, 29, 83),
    ] {
        mark(&mut blocked, r.0, r.1, r.2, r.3);
    }
    // Keep, towers, stalls, fountain and well.
    mark(&mut blocked, -30, 30, 30, 86);
    for &(cx, cz, half) in &[
        (-112, -112, 8), (112, -112, 8), (-112, 112, 8), (112, 112, 8),
        (-106, 0, 6), (106, 0, 6), (0, 106, 6),
        (-10, -111, 4), (10, -111, 4),
    ] {
        mark(&mut blocked, cx - half - 1, cz - half - 1, cx + half + 1, cz + half + 1);
    }
    mark(&mut blocked, -4, 13, 4, 21); // fountain
    for &(x0, z0, x1, z1) in &stalls {
        mark(&mut blocked, x0 - 1, z0 - 1, x1 + 1, z1 + 1);
    }
    mark(&mut blocked, -64, 21, -60, 25); // well
    // House roofs (including overhang) and doorsteps.
    for lot in lots {
        let x1 = lot.x0 + lot.w - 1;
        let z1 = lot.z0 + lot.d - 1;
        mark(&mut blocked, lot.x0 - 1, lot.z0 - 1, x1 + 1, z1 + 1);
    }
    let free_rect = |b: &[(i32, i32, i32, i32)], x0: i32, z0: i32, x1: i32, z1: i32| -> bool {
        if x0 < -122 || x1 > 122 || z0 < -178 || z1 > 122 {
            return false;
        }
        for &(bx0, bz0, bx1, bz1) in b {
            if x0 <= bx1 && x1 >= bx0 && z0 <= bz1 && z1 >= bz0 {
                return false;
            }
        }
        true
    };

    // Curated tree spots around the town (filtered for collision-free yards).
    let mut tree_spots: Vec<(i32, i32)> = Vec::new();
    for &x in &[-97, -73, -49, -17, 18, 49, 78, 100] {
        for &z in &[-77, -36, 8, 29, 86, 92] {
            tree_spots.push((x, z));
        }
    }
    for &x in &[-70, -50, -30, 30, 50, 69] {
        for &z in &[52, 58, 66] {
            tree_spots.push((x, z));
        }
    }
    for &x in &[-74, 74] {
        for &z in &[-100, -85, -40, -10, 40, 80] {
            tree_spots.push((x, z));
        }
    }
    for &(x, z) in &[
        (-66, 5), (-36, 5), (36, 5), (66, 5),
        (-66, 28), (-36, 28), (36, 28), (66, 28),
    ] {
        tree_spots.push((x, z));
    }
    for &x in &[-54, -34, 34, 54] {
        for &z in &[50, 56, 62, 68] {
            tree_spots.push((x, z));
        }
    }
    let mut lamp_spots: Vec<(i32, i32)> = Vec::new();
    for &z in &[-102, -90, -78, -63, -52, -41, -32, -18, -8] {
        lamp_spots.push((-5, z));
        lamp_spots.push((5, z));
    }
    for &x in &[-78, -68, 68, 78] {
        for &z in &[-98, -82, -50, -14, 20, 44, 60, 96] {
            lamp_spots.push((x, z));
        }
    }
    for &z in &[-74, -64, -30, -20, -6, 86] {
        for &x in &[-98, -88, -58, -48, -22, 22, 48, 58, 88, 98] {
            lamp_spots.push((x, z));
        }
    }
    // A few plaza-edge posts outside the stall footprints.
    for &(x, z) in &[(-66, 3), (66, 3), (-66, 31), (66, 31)] {
        lamp_spots.push((x, z));
    }
    let mut garden_spots: Vec<(i32, i32)> = Vec::new();
    for &x in &[-56, -42, 38, 52] {
        garden_spots.push((x, 52));
        garden_spots.push((x, 63));
    }
    let mut shed_spots: Vec<(i32, i32)> = Vec::new();
    for &x in &[-96, -66, -46, 40, 60, 88] {
        shed_spots.push((x, 58));
    }
    for &x in &[-97, -58, -26, 18, 49, 92] {
        shed_spots.push((x, -42));
    }
    for &x in &[-97, -58, 18, 49, 92] {
        shed_spots.push((x, -104));
    }
    shed_spots.push((-39, -104));

    let mut added_trees = 0usize;
    let mut added_lamps = 0usize;
    let mut added_gardens = 0usize;
    let mut added_sheds = 0usize;
    // Core dressing order: gardens and sheds first, then lamps, then trees.
    for &(x, z) in &garden_spots {
        if g.room() < RESERVE + 5 {
            break;
        }
        if free_rect(&blocked, x, z, x + 5, z + 5) {
            g.fence_x(x, x + 5, z);
            g.fence_x(x, x + 5, z + 5);
            g.fence_z(z + 1, z + 4, x);
            g.fence_z(z + 1, z + 4, x + 5);
            g.b(x + 1, BASE, z + 1, x + 4, BASE, z + 4, WHEAT_RIPE);
            mark(&mut blocked, x, z, x + 5, z + 5);
            added_gardens += 1;
        }
    }
    for &(x, z) in &shed_spots {
        if added_sheds >= 12 || g.room() < RESERVE + 8 {
            break;
        }
        if free_rect(&blocked, x - 1, z - 1, x + 7, z + 6) {
            g.shed(x, z, 7, 5, PLANK, BRICK);
            mark(&mut blocked, x - 1, z - 1, x + 7, z + 6);
            added_sheds += 1;
        }
    }
    for &(x, z) in &lamp_spots {
        if added_lamps >= 34 || g.room() < RESERVE + 2 {
            break;
        }
        if free_rect(&blocked, x, z, x, z) {
            g.lamp(x, z);
            mark(&mut blocked, x, z, x, z);
            added_lamps += 1;
        }
    }
    for &(x, z) in &tree_spots {
        if g.room() < RESERVE + 2 {
            break;
        }
        if free_rect(&blocked, x - 2, z - 2, x + 2, z + 2) {
            g.tree(x, z);
            mark(&mut blocked, x - 2, z - 2, x + 2, z + 2);
            added_trees += 1;
        }
    }
    // Expand into remaining safe yards until the reserve window is reached.
    let mut gx = -102i32;
    while gx <= 102 && g.room() > 180 {
        let mut gz = -103i32;
        while gz <= 103 && g.room() > 180 {
            if free_rect(&blocked, gx - 2, gz - 2, gx + 2, gz + 2) {
                g.tree(gx, gz);
                mark(&mut blocked, gx - 2, gz - 2, gx + 2, gz + 2);
                added_trees += 1;
            }
            gz += 8;
        }
        gx += 8;
    }
    // The greedy insert order leaves some mergeable edges; settle to the
    // loaded-save record count, then grow the outer town dressing until the
    // loaded save itself has the preferred 150-190 spare edits.
    let mut compact_passes = 0usize;
    let mut extra_sheds = 0usize;
    let mut extra_gardens = 0usize;
    let mut extra_lamps = 0usize;
    let mut extra_outer_trees = 0usize;
    for _ in 0..6 {
        compact(&mut g.ed);
        compact_passes += 1;
        println!("  pass {}: {} records, {} free", compact_passes, g.ed.len(), g.room());
        if g.room() <= 190 && g.room() >= 100 {
            break;
        }
        if g.room() <= 190 {
            break;
        }
        let live_floor = 145usize;
        // Extra outbuildings in spare yards.
        if extra_sheds < 10 {
            let mut sz = -101i32;
            while sz <= 100 && extra_sheds < 10 && g.room() > live_floor + 8 {
                let mut sx = -102i32;
                while sx <= 100 && extra_sheds < 10 && g.room() > live_floor + 8 {
                    if free_rect(&blocked, sx - 1, sz - 1, sx + 7, sz + 6) {
                        g.shed(sx, sz, 7, 5, PLANK, BRICK);
                        mark(&mut blocked, sx - 1, sz - 1, sx + 7, sz + 6);
                        extra_sheds += 1;
                    }
                    sx += 4;
                }
                sz += 4;
            }
        }
        // Extra fenced vegetable gardens.
        if extra_gardens < 10 {
            let mut gz0 = -101i32;
            while gz0 <= 100 && extra_gardens < 10 && g.room() > live_floor + 5 {
                let mut gx0 = -102i32;
                while gx0 <= 100 && extra_gardens < 10 && g.room() > live_floor + 5 {
                    if free_rect(&blocked, gx0, gz0, gx0 + 5, gz0 + 5) {
                        g.fence_x(gx0, gx0 + 5, gz0);
                        g.fence_x(gx0, gx0 + 5, gz0 + 5);
                        g.fence_z(gz0 + 1, gz0 + 4, gx0);
                        g.fence_z(gz0 + 1, gz0 + 4, gx0 + 5);
                        g.b(gx0 + 1, BASE, gz0 + 1, gx0 + 4, BASE, gz0 + 4, WHEAT_RIPE);
                        mark(&mut blocked, gx0, gz0, gx0 + 5, gz0 + 5);
                        extra_gardens += 1;
                    }
                    gx0 += 4;
                }
                gz0 += 4;
            }
        }
        // More curbside lamps from the planned street grid.
        for &(x, z) in &lamp_spots {
            if extra_lamps >= 28 || g.room() <= live_floor + 2 {
                break;
            }
            if free_rect(&blocked, x, z, x, z) {
                g.lamp(x, z);
                mark(&mut blocked, x, z, x, z);
                extra_lamps += 1;
            }
        }
        // Fill remaining room with more yard trees from a finer grid.
        let mut tx = -102i32;
        while tx <= 102 && g.room() > live_floor + 1 {
            let mut tz = -103i32;
            while tz <= 103 && g.room() > live_floor + 1 {
                if free_rect(&blocked, tx - 2, tz - 2, tx + 2, tz + 2) {
                    g.tree(tx, tz);
                    mark(&mut blocked, tx - 2, tz - 2, tx + 2, tz + 2);
                    added_trees += 1;
                }
                tz += 5;
            }
            tx += 5;
        }
        // Build the outer hamlet after compacting the core town.
        for (k, lot) in outer_lots[built_outer..].iter().enumerate() {
            if g.room() < RESERVE + 10 || g.chunks() >= 248 {
                break;
            }
            let idx = built_outer + k;
            g.house(
                lot.x0, lot.z0, lot.w, lot.d, lot.h, lot.front,
                wall_mats[(idx * 3 + 1) % wall_mats.len()],
                roof_mats[(idx + 1) % roof_mats.len()],
                floor_mats[idx % floor_mats.len()],
                trim, glass, idx % 2 == 0,
            );
            let x1 = lot.x0 + lot.w - 1;
            let z1 = lot.z0 + lot.d - 1;
            mark(&mut blocked, lot.x0 - 1, lot.z0 - 1, x1 + 1, z1 + 1);
            built_outer += 1;
        }
        // A little orchard/tree dressing around the outer houses.
        for &(x, z) in &[
            (22, -128), (50, -135), (-54, -128), (-34, -147),
            (48, -162), (-68, -160), (67, -150), (-72, -142),
            (20, -142), (-22, -153), (42, -122), (-58, -120),
        ] {
            if g.room() <= 120 || extra_outer_trees >= 10 {
                break;
            }
            if free_rect(&blocked, x - 2, z - 2, x + 2, z + 2) {
                g.tree(x, z);
                mark(&mut blocked, x - 2, z - 2, x + 2, z + 2);
                extra_outer_trees += 1;
            }
        }
    }
    let s_dress = g.ed.len() - s6;

    let mut cells = 0usize;
    g.ed.for_each(|_, _, _, _, _| cells += 1);
    let records = g.ed.len();
    let chunks = g.chunks();
    let free = g.room();

    let mut ws = WorldSave::new(Player::new_at(0, BASE * 64, -112 * 64), 0, 0, 0);
    ws.name = *b"CASTLETN";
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

    println!("castle town: {} records / {} ({} free), {} cells, {} home chunks", records, EDIT_CAP, free, cells, chunks);
    println!("  boxes inserted: {}  failures: {}", g.boxes, g.fails);
    println!("  houses: {} town + {} outer hamlet", built, built_outer);
    println!("  records by section: paving={} walls={} towers={} gatehouse+keep={} houses={} plaza+diagonal={} dressing={}",
        s_pave, s_wall, s_towers, s_keep, s_houses, s_diag, s_dress);
    println!("  dressing added: {} trees, {} lamps, {} gardens, {} sheds (+{} extra sheds, {} extra gardens, {} extra lamps, {} compact passes)",
        added_trees, added_lamps, added_gardens, added_sheds, extra_sheds, extra_gardens, extra_lamps, compact_passes);
    println!("  payload bytes: {} (V{}), card: {}", payload.len(), save::VERSION, out);
    if let Ok(entries) = card.list() {
        for e in entries {
            let name = std::str::from_utf8(&e.name[..e.name_len as usize]).unwrap_or("?");
            if name.contains("VOXIDE01") {
                println!("  memory-card file: {} blocks ({} B card space)", e.blocks, e.blocks as usize * 8192);
            }
        }
    }
    let mut check = CardFile::open(&out).unwrap();
    let back = save::load_world(&mut check, 0).expect("load castle");
    println!("  reloaded: {} records, {} cells, name={}", back.edits.len(), count_cells(&back.edits), save::clean_name_str(&back.name));
}

fn count_cells(ed: &Edits) -> usize {
    let mut n = 0usize;
    ed.for_each(|_, _, _, _, _| n += 1);
    n
}
