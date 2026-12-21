//! Minimal host copy of `psx_fx::rng` used by shared PS1 modules.

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LcgRng(u32);

impl LcgRng {
    pub const fn new(seed: u32) -> Self {
        Self(seed)
    }
    pub fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        self.0
    }
    pub fn next_mixed(&mut self) -> u32 {
        let x = self.next();
        x ^ (x >> 16)
    }
    pub fn below(&mut self, max: u32) -> u32 {
        if max == 0 {
            0
        } else {
            self.next_mixed() % max
        }
    }
    pub fn state(self) -> u32 {
        self.0
    }
}
