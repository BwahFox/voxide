//! The block-state palette.
//!
//! A world cell is one byte. Ids below 128 are the *kinds* (what the inventory,
//! recipes, hardness and drops talk about). A kind that has to carry state in
//! the world (a door's facing and swing, a bed's head or foot, a torch's wall,
//! a lever's switch) is a *family*: its state 0 is the kind's own id and its
//! other states take ids from 128 up, handed out in the order of `FAMILIES`.
//! That is the shape Java settled on when it flattened block metadata into one
//! global palette of states, and it gives the same properties here:
//!
//! - the state is part of the cell, so it travels with the block through the
//!   run-length store, the edit log, the save, a piston push and a blast with
//!   no side table to keep in step;
//! - everything that only cares *which* block this is calls `kind_of`;
//! - the id space is the only price: 58 of the 128 spare ids at the moment.
//!
//! Only state that has to survive a save lives here. Derived state (the power
//! a redstone wire carries, whether a redstone torch is lit) is recomputed by
//! `redstone.rs` and kept out of the world.
//!
//! Plain data with no dependencies beyond the kind constants, so the host
//! tests include this file as it is.

use crate::{BED, DOOR_C, LADDER, LEVER, PISTON, PISTON_HEAD, RAIL, RSTORCH, SIGN, TORCH};

/// First id past the kinds.
pub const EXT0: u8 = 128;
/// Signs that can stand at once; the cell state picks one of this many slots.
pub const SIGN_STATES: u8 = 16;
/// Rail states: 0 legacy unoriented flat (all four ports), 1 flat NS,
/// 2 flat EW, 3..6 ascending toward +Z/+X/-Z/-X.
pub const RAIL_STATES: u8 = 7;

/// A kind whose cells carry `states` states (state 0 is the kind itself).
#[derive(Copy, Clone)]
pub struct Family {
    pub kind: u8,
    pub states: u8,
}

pub const FAMILIES: [Family; 10] = [
    // bit 0 open, bits 1..2 facing, bit 3 upper half
    // bits 0..2 open/facing, bit 3 upper, bit 4 hinge side (0 legacy/default)
    Family {
        kind: DOOR_C,
        states: 32,
    },
    // bits 0..1 facing (the way from the foot to the head), bit 2 head
    Family {
        kind: BED,
        states: 8,
    },
    // 0 on the floor, 1..4 on a wall facing 0..3
    Family {
        kind: TORCH,
        states: 5,
    },
    Family {
        kind: RSTORCH,
        states: 5,
    },
    // mount (0 floor, 1..4 wall) + 5 when switched on
    Family {
        kind: LEVER,
        states: 10,
    },
    // 0..3 facing (the way the panel looks, away from its wall)
    Family {
        kind: LADDER,
        states: 4,
    },
    // direction (see `piston`) + 6 when extended
    Family {
        kind: PISTON,
        states: 12,
    },
    // the head of an extended piston, by direction
    Family {
        kind: PISTON_HEAD,
        states: 6,
    },
    // sign text slot 0..15
    Family {
        kind: SIGN,
        states: SIGN_STATES,
    },
    // see RAIL_STATES: legacy flat, NS, EW, ascending +Z/+X/-Z/-X
    Family {
        kind: RAIL,
        states: RAIL_STATES,
    },
];

const NFAM: usize = FAMILIES.len();

/// Number of ext ids in the original contiguous family runs (door states
/// 0..15 + every other family). Kept stable so old save ids never move.
const EXT_BASE_USED: usize = {
    let mut n = 0;
    let mut i = 0;
    while i < NFAM {
        let f = FAMILIES[i];
        if f.kind == RAIL {
            i += 1;
            continue;
        }
        let s = if f.kind == DOOR_C {
            16
        } else {
            f.states as usize
        };
        n += s - 1;
        i += 1;
    }
    n
};
/// Extra door states 16..31 (the mirrored-hinge half) live after every
/// original ext id, so existing saves keep decoding every cell unchanged.
const DOOR_HINGE_EXTRA: usize = 16;
const DOOR_EXTRA_FIRST: u8 = (EXT0 as usize + EXT_BASE_USED) as u8;
/// Tool item ids 217..=232 live in the inventory item space; the world palette
/// leaves that gap untouched so old v25 tool stacks keep their ids. Rail states
/// 1..6 start after the door-hinge extras + that reserve: 233..=238.
pub const RAIL_EXT_FIRST: u8 = (EXT0 as usize + EXT_BASE_USED + DOOR_HINGE_EXTRA + 16) as u8;
const RAIL_OFF: usize = (RAIL_EXT_FIRST as usize) - (EXT0 as usize);
const RAIL_EXTRA: usize = RAIL_STATES as usize - 1;
/// Number of ext ids in use (assigned ids are 128..=216 plus 233..=238).
pub const EXT_USED: usize = EXT_BASE_USED + DOOR_HINGE_EXTRA + RAIL_EXTRA;
const _: () = assert!(RAIL_OFF + RAIL_EXTRA <= 128);
const _: () = assert!(
    EXT0 as usize + EXT_USED <= 256,
    "the palette outgrew a byte"
);

const NONE: u8 = 0xFF;

/// Per ext id: kind, state; per kind: its family; per family: first ext id.
struct Tables {
    kind: [u8; 128],
    state: [u8; 128],
    fam_of: [u8; 128],
    first: [u8; NFAM],
}

const fn build() -> Tables {
    let mut t = Tables {
        kind: [0; 128],
        state: [0; 128],
        fam_of: [NONE; 128],
        first: [0; NFAM],
    };
    let mut next = EXT0 as usize;
    let mut i = 0;
    while i < NFAM {
        let f = FAMILIES[i];
        if f.kind == RAIL {
            i += 1;
            continue;
        }
        let base_states = if f.kind == DOOR_C {
            16
        } else {
            f.states as usize
        };
        t.fam_of[f.kind as usize] = i as u8;
        t.first[i] = next as u8;
        let mut s = 1;
        while s < base_states {
            t.kind[next - EXT0 as usize] = f.kind;
            t.state[next - EXT0 as usize] = s as u8;
            next += 1;
            s += 1;
        }
        i += 1;
    }
    let mut s = 16u8;
    while s < 32 {
        t.kind[next - EXT0 as usize] = DOOR_C;
        t.state[next - EXT0 as usize] = s;
        next += 1;
        s += 1;
    }
    // Rail family gets the ids after the door-hinge extras and the 16-id tool
    // item reserve (233..=238).
    let mut i = 0;
    while i < NFAM {
        let f = FAMILIES[i];
        if f.kind == RAIL {
            t.fam_of[f.kind as usize] = i as u8;
            t.first[i] = RAIL_EXT_FIRST;
            let mut s = 1;
            while s < f.states {
                let id = RAIL_EXT_FIRST as usize + s as usize - 1;
                t.kind[id - EXT0 as usize] = f.kind;
                t.state[id - EXT0 as usize] = s as u8;
                s += 1;
            }
            break;
        }
        i += 1;
    }
    t
}

const T: Tables = build();
static KIND: [u8; 128] = T.kind;
static STATE: [u8; 128] = T.state;
static FAM_OF: [u8; 128] = T.fam_of;
static FIRST: [u8; NFAM] = T.first;

/// The kind of a cell: itself below 128, else the family it belongs to. An id
/// no family hands out (a corrupt save) answers AIR.
#[inline(always)]
pub fn kind_of(b: u8) -> u8 {
    if b < EXT0 {
        b
    } else {
        KIND[(b - EXT0) as usize]
    }
}

/// `kind_of` for building tables at compile time.
pub const fn kind_of_c(b: u8) -> u8 {
    if b < EXT0 {
        b
    } else {
        T.kind[(b - EXT0) as usize]
    }
}

/// The state of a cell within its kind's family (0 for a plain kind).
#[inline(always)]
pub fn state_of(b: u8) -> u8 {
    if b < EXT0 {
        0
    } else {
        STATE[(b - EXT0) as usize]
    }
}

/// The cell for `kind` in `state`. A kind without a family only has state 0.
#[inline]
pub fn make(kind: u8, state: u8) -> u8 {
    if state == 0 || kind >= EXT0 {
        return kind;
    }
    if kind == DOOR_C && state >= 16 {
        return if state < 32 {
            DOOR_EXTRA_FIRST + (state - 16)
        } else {
            kind
        };
    }
    let f = FAM_OF[kind as usize];
    if f == NONE || state >= FAMILIES[f as usize].states {
        return kind;
    }
    FIRST[f as usize] + state - 1
}

/// True when `b` is a cell this palette can hold (not an unassigned ext id).
#[inline]
pub fn valid(b: u8) -> bool {
    if b < EXT0 {
        return true;
    }
    let i = (b - EXT0) as usize;
    i < EXT_BASE_USED + DOOR_HINGE_EXTRA || (i >= RAIL_OFF && i < RAIL_OFF + RAIL_EXTRA)
}

/// Same kind, other state.
#[inline]
pub fn with_state(b: u8, state: u8) -> u8 {
    make(kind_of(b), state)
}

/// What a saved or legacy cell becomes now: ids this palette does not hold turn
/// to AIR, and the one-block open door of the older saves (id 47) becomes the
/// lower half of an open door. Saves from before the palette have no ext ids.
pub fn migrate(b: u8) -> u8 {
    if b == 47 {
        return door(false, 0, true);
    }
    if valid(b) {
        b
    } else {
        0
    }
}

// ---- Facing: 0 +Z, 1 +X, 2 -Z, 3 -X (the quarter of the yaw, 0 looks along +Z).

pub const FDX: [i32; 4] = [0, 1, 0, -1];
pub const FDZ: [i32; 4] = [1, 0, -1, 0];

/// The facing a Q12 yaw looks along.
#[inline]
pub fn facing_of_yaw(yaw: u16) -> u8 {
    ((((yaw as i32 & 0x0FFF) + 512) >> 10) & 3) as u8
}

/// The facing that looks the other way.
#[inline]
pub fn opposite(f: u8) -> u8 {
    (f + 2) & 3
}

/// The facing a unit step in x/z is, if it is one.
#[inline]
pub fn facing_of_step(dx: i32, dz: i32) -> Option<u8> {
    match (dx, dz) {
        (0, 1) => Some(0),
        (1, 0) => Some(1),
        (0, -1) => Some(2),
        (-1, 0) => Some(3),
        _ => None,
    }
}

// ---- Door: the closed panel stands on the near edge (the side the placer stands
// on, opposite the facing) and swings to the hinge's edge, the placer's left,
// when open.

/// Door cell state: bit 0 open, bits 1..2 facing, bit 3 upper half.
/// `door` keeps the legacy/default hinge side (0), so old saves and single
/// doors look and behave as before; `door_hinged` adds bit 4 for the
/// mirrored hinge of a double-door leaf.
#[inline]
pub fn door_hinged(upper: bool, facing: u8, open: bool, hinge: bool) -> u8 {
    make(
        DOOR_C,
        open as u8
            | (facing & 3) << 1
            | (upper as u8) << 3
            | (hinge as u8) << 4,
    )
}
#[inline]
pub fn door(upper: bool, facing: u8, open: bool) -> u8 {
    door_hinged(upper, facing, open, false)
}
#[inline]
pub fn is_door(b: u8) -> bool {
    kind_of(b) == DOOR_C
}
#[inline]
pub fn door_open(b: u8) -> bool {
    state_of(b) & 1 != 0
}
#[inline]
pub fn door_facing(b: u8) -> u8 {
    (state_of(b) >> 1) & 3
}
#[inline]
pub fn door_upper(b: u8) -> bool {
    state_of(b) & 8 != 0
}
#[inline]
pub fn door_hinge(b: u8) -> bool {
    state_of(b) & 16 != 0
}

// ---- Bed.

#[inline]
pub fn bed(head: bool, facing: u8) -> u8 {
    make(BED, (facing & 3) | (head as u8) << 2)
}
#[inline]
pub fn is_bed(b: u8) -> bool {
    kind_of(b) == BED
}
#[inline]
pub fn bed_head(b: u8) -> bool {
    state_of(b) & 4 != 0
}
/// The way from the foot half to the head half.
#[inline]
pub fn bed_facing(b: u8) -> u8 {
    state_of(b) & 3
}

// ---- Signs: the state is the text slot index.

#[inline]
pub fn sign(slot: u8) -> u8 {
    make(SIGN, slot % SIGN_STATES)
}
#[inline]
pub fn is_sign(b: u8) -> bool {
    kind_of(b) == SIGN
}
#[inline]
pub fn sign_slot(b: u8) -> u8 {
    state_of(b)
}

// ---- Rails: flat NS/EW and ascending directions (state 2..5 = +Z/+X/-Z/-X).
// A slope block sits in the lower cell and rises toward its direction; its
// high port is at y+1 and its low port at y.

#[inline]
pub fn rail(state: u8) -> u8 {
    make(RAIL, state % RAIL_STATES)
}
#[inline]
pub fn is_rail(b: u8) -> bool {
    kind_of(b) == RAIL
}
/// State of a rail cell; 0 for non-rails.
#[inline]
pub fn rail_state(b: u8) -> u8 {
    if kind_of(b) == RAIL {
        state_of(b)
    } else {
        0
    }
}
/// Ascending slope direction (facing index 0 +Z, 1 +X, 2 -Z, 3 -X), if any.
#[inline]
pub fn rail_slope_dir(b: u8) -> Option<u8> {
    let s = rail_state(b);
    if s >= 3 {
        Some((s - 3) & 3)
    } else {
        None
    }
}

// ---- Pistons: a direction in the order of `crate::DIRS` (+X -X +Y -Y +Z -Z),
// stored from up so that state 0, the kind itself, is a retracted piston facing up.

#[inline]
pub fn piston(dir: u8, extended: bool) -> u8 {
    make(PISTON, (dir + 4) % 6 + if extended { 6 } else { 0 })
}
#[inline]
pub fn piston_head(dir: u8) -> u8 {
    make(PISTON_HEAD, (dir + 4) % 6)
}
/// The way a piston or its head faces.
#[inline]
pub fn piston_dir(b: u8) -> u8 {
    (state_of(b) % 6 + 2) % 6
}
#[inline]
pub fn piston_extended(b: u8) -> bool {
    kind_of(b) == PISTON && state_of(b) >= 6
}

// ---- Wall-mounted things: torches, levers, ladders.

/// Mount 0 floor, 1..4 wall with the object facing 0..3 (away from the wall).
#[inline]
pub fn mount_of(b: u8) -> u8 {
    match kind_of(b) {
        TORCH | RSTORCH => state_of(b),
        LEVER => state_of(b) % 5,
        _ => 0,
    }
}
#[inline]
pub fn lever_on(b: u8) -> bool {
    kind_of(b) == LEVER && state_of(b) >= 5
}
#[inline]
pub fn lever(mount: u8, on: bool) -> u8 {
    make(LEVER, mount % 5 + if on { 5 } else { 0 })
}
#[inline]
pub fn ladder_facing(b: u8) -> u8 {
    state_of(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_round_trips() {
        let mut i = 0;
        while i < FAMILIES.len() {
            let f = FAMILIES[i];
            for s in 0..f.states {
                let b = make(f.kind, s);
                assert_eq!(kind_of(b), f.kind);
                assert_eq!(state_of(b), s);
                assert!(valid(b));
            }
            i += 1;
        }
    }

    #[test]
    fn ext_ids_are_dense_and_distinct() {
        let mut seen = [false; 256];
        for i in 0..FAMILIES.len() {
            let f = FAMILIES[i];
            for s in 1..f.states {
                let b = make(f.kind, s) as usize;
                assert!(b >= EXT0 as usize);
                assert!(!seen[b], "id {b} handed out twice");
                seen[b] = true;
            }
        }
        assert!(valid(RAIL_EXT_FIRST));
        assert!(valid(RAIL_EXT_FIRST + RAIL_STATES - 2));
        assert!(!valid(RAIL_EXT_FIRST + RAIL_STATES - 1));
        assert!(!valid(217));
        assert!(!valid(232));
        assert_eq!(kind_of(255), 0);
    }


    #[test]
    fn rail_states_cover_flat_axes_and_four_slopes() {
        assert_eq!(RAIL, rail(0));
        assert_eq!(RAIL_EXT_FIRST, 233);
        assert_eq!(rail(1), 233);
        assert_eq!(rail(2), 234);
        assert_eq!(rail(3), 235);
        assert_eq!(rail(4), 236);
        assert_eq!(rail(5), 237);
        assert_eq!(rail(6), 238);
        for s in 0..RAIL_STATES {
            let b = rail(s);
            assert!(is_rail(b));
            assert_eq!(rail_state(b), s);
            if s < 3 {
                assert_eq!(rail_slope_dir(b), None);
            } else {
                assert_eq!(rail_slope_dir(b), Some(s - 3));
            }
        }
        assert_eq!(rail(RAIL_STATES), rail(0));
        // 1.0's unnumbered rail and every old ext id keep their exact bytes.
        assert_eq!(make(RAIL, 0), 125);
        assert_eq!(rail_state(125), 0);
    }

    #[test]
    fn door_fields_pack() {
        for upper in [false, true] {
            for f in 0..4 {
                for open in [false, true] {
                    let b = door(upper, f, open);
                    assert!(is_door(b));
                    assert_eq!(
                        (door_upper(b), door_facing(b), door_open(b)),
                        (upper, f, open)
                    );
                }
            }
        }
        assert_eq!(door(false, 0, false), DOOR_C);
        for upper in [false, true] {
            for f in 0..4 {
                for open in [false, true] {
                    let b = door_hinged(upper, f, open, true);
                    assert!(is_door(b));
                    assert!(door_hinge(b));
                    assert_eq!(
                        (door_upper(b), door_facing(b), door_open(b)),
                        (upper, f, open)
                    );
                }
            }
        }
        assert!(!door_hinge(door(false, 0, false)));
    }

    #[test]
    fn original_ext_ids_do_not_move_for_hinged_doors() {
        // New hinge ids live past every original family; old ids keep their
        // exact bytes so v1-v22 saves decode unchanged.
        for i in 0..128u16 {
            let b = EXT0 + i as u8;
            if !valid(b) {
                continue;
            }
            let k = kind_of(b);
            let s = state_of(b);
            if k == DOOR_C && s >= 16 {
                assert_eq!(make(k, s), b);
            }
        }
        // Old first ext ids are unchanged: door state 1 = 128, bed state 1 = 143.
        assert_eq!(make(DOOR_C, 1), EXT0);
        assert_eq!(kind_of(EXT0), DOOR_C);
        assert_eq!(make(BED, 1), 143);
        assert_eq!(kind_of(143), BED);
    }

    #[test]
    fn bed_and_lever_fields_pack() {
        for head in [false, true] {
            for f in 0..4 {
                let b = bed(head, f);
                assert!(is_bed(b));
                assert_eq!((bed_head(b), bed_facing(b)), (head, f));
            }
        }
        for m in 0..5 {
            for on in [false, true] {
                let b = lever(m, on);
                assert_eq!((mount_of(b), lever_on(b)), (m, on));
            }
        }
    }

    #[test]
    fn sign_slots_round_trip() {
        for s in 0..SIGN_STATES {
            let b = sign(s);
            assert!(is_sign(b));
            assert_eq!(sign_slot(b), s);
        }
    }

    #[test]
    fn legacy_open_door_becomes_a_lower_open_door() {
        let b = migrate(47);
        assert!(is_door(b) && door_open(b) && !door_upper(b));
        assert_eq!(migrate(EXT0 + EXT_USED as u8), 0);
        assert_eq!(migrate(20), 20);
    }

    #[test]
    fn yaw_quarters() {
        assert_eq!(facing_of_yaw(0), 0);
        assert_eq!(facing_of_yaw(0x400), 1);
        assert_eq!(facing_of_yaw(0x800), 2);
        assert_eq!(facing_of_yaw(0xC00), 3);
        assert_eq!(facing_of_yaw(0xFFF), 0);
    }
}
