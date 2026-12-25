//! Host-side GTE shim, matching the upstream per-thread software GTE and
//! feeding high-precision RTPS/RTPT projections to the PGXP vertex cache.

use core::cell::RefCell;
use psx_gte_core::Gte;

std::thread_local! {
    static GTE: RefCell<Gte> = RefCell::new(Gte::new());
}

pub fn read_data(idx: u8) -> u32 {
    GTE.with(|g| g.borrow().read_data(idx))
}

pub fn write_data(idx: u8, value: u32) {
    GTE.with(|g| g.borrow_mut().write_data(idx, value));
}

pub fn read_control(idx: u8) -> u32 {
    GTE.with(|g| g.borrow().read_control(idx))
}

pub fn write_control(idx: u8, value: u32) {
    GTE.with(|g| g.borrow_mut().write_control(idx, value));
}

#[inline]
fn unpack_i16_pair(word: u32) -> (i16, i16) {
    (word as u16 as i16, (word >> 16) as u16 as i16)
}

struct HpInputs {
    v: [[i16; 3]; 3],
    rt: [[f64; 3]; 3],
    tr: [f64; 3],
    ofx: f64,
    ofy: f64,
    h: f64,
}

fn gather_hp(g: &Gte) -> HpInputs {
    let read_v = |xy: u8, z: u8| -> [i16; 3] {
        let (x, y) = unpack_i16_pair(g.read_data(xy));
        let z = g.read_data(z) as i16;
        [x, y, z]
    };
    let (r00, r01) = unpack_i16_pair(g.read_control(0));
    let (r02, r10) = unpack_i16_pair(g.read_control(1));
    let (r11, r12) = unpack_i16_pair(g.read_control(2));
    let (r20, r21) = unpack_i16_pair(g.read_control(3));
    let r22 = g.read_control(4) as i16;
    let rt = [
        [r00 as f64, r01 as f64, r02 as f64],
        [r10 as f64, r11 as f64, r12 as f64],
        [r20 as f64, r21 as f64, r22 as f64],
    ];
    let tr = [
        g.read_control(5) as i32 as f64,
        g.read_control(6) as i32 as f64,
        g.read_control(7) as i32 as f64,
    ];
    let ofx = (g.read_control(24) as i32) as f64 / 65536.0;
    let ofy = (g.read_control(25) as i32) as f64 / 65536.0;
    let h = (g.read_control(26) & 0xffff) as f64;
    HpInputs {
        v: [read_v(0, 1), read_v(2, 3), read_v(4, 5)],
        rt,
        tr,
        ofx,
        ofy,
        h,
    }
}

/// High-precision equivalent of RTPS for vertex `idx` (sf=1 path used by the
/// game). Returns `(sx, sy, depth)` in PS1 screen coordinates; `None` when
/// behind/at the eye where the fixed-point clamp path is what the game
/// visually expects anyway.
fn hp_project(inp: &HpInputs, idx: usize) -> Option<(f64, f64, f64)> {
    let v = inp.v[idx];
    let row = |r: usize| -> f64 {
        inp.tr[r]
            + (inp.rt[r][0] * f64::from(v[0])
                + inp.rt[r][1] * f64::from(v[1])
                + inp.rt[r][2] * f64::from(v[2]))
                / 4096.0
    };
    let x = row(0);
    let y = row(1);
    let z = row(2);
    if !(z > 0.0001) {
        return None;
    }
    Some((inp.ofx + inp.h * x / z, inp.ofy + inp.h * y / z, z))
}

fn record_projection(inp: &HpInputs, slot: usize, idx: usize, sxy_word: u32) {
    let Some((x, y, z)) = hp_project(inp, idx) else {
        return;
    };
    let (sx, sy) = unpack_i16_pair(sxy_word);
    // Only record vertices the GPU could actually receive (the game clamps
    // or skips the rest anyway).
    let _ = slot;
    voxide_pgxp::record(sx, sy, x, y, z);
}

pub fn execute(instr: u32) {
    let opcode = instr & 0x3f;
    let is_rtps = opcode == 0x01;
    let is_rtpt = opcode == 0x30;
    let sf = (instr >> 19) & 1 != 0;
    let track = (is_rtps || is_rtpt) && sf;
    let inp = if track {
        Some(GTE.with(|g| gather_hp(&g.borrow())))
    } else {
        None
    };
    GTE.with(|g| g.borrow_mut().execute(instr));
    if let Some(inp) = inp {
        GTE.with(|g| {
            let g = g.borrow();
            if is_rtps {
                record_projection(&inp, 2, 0, g.read_data(14));
            } else {
                // RTPT pushes V0,V1,V2 into SXY0..SXY2.
                record_projection(&inp, 0, 0, g.read_data(12));
                record_projection(&inp, 1, 1, g.read_data(13));
                record_projection(&inp, 2, 2, g.read_data(14));
            }
        });
    }
}

pub fn reset() {
    GTE.with(|g| *g.borrow_mut() = Gte::new());
}

pub fn with<R>(f: impl FnOnce(&mut Gte) -> R) -> R {
    GTE.with(|g| f(&mut g.borrow_mut()))
}
