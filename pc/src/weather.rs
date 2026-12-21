//! Host weather: sky visibility helper for shared mob code; the full weather
//! cycle lives in the simulation/game layer.

use crate::shim;

/// Is the column above (bx, by, bz) open to the sky?
pub fn sky_above(bx: i32, by: i32, bz: i32) -> bool {
    shim::with_world(|w| {
        let d = w.dim;
        let mut y = by.max(0);
        while y < crate::terrain::CH {
            let b = w.get(d, bx, y, bz);
            if b != crate::AIR && !crate::world::is_cross_plant(b) {
                return false;
            }
            y += 1;
        }
        true
    })
}
