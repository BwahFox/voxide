//! Host CD-ROM controller surface used by the game's asset lookups.

pub mod reader;
pub mod wait;
pub mod xa;

pub struct Response {
    bytes: [u8; 16],
    len: usize,
}

impl Response {
    pub const fn empty() -> Self {
        Self { bytes: [0; 16], len: 0 }
    }
    pub fn new(src: &[u8]) -> Self {
        let mut bytes = [0u8; 16];
        let len = src.len().min(16);
        bytes[..len].copy_from_slice(&src[..len]);
        Self { bytes, len }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CdError;

pub const fn bin_to_bcd(v: u8) -> u8 {
    ((v / 10) << 4) | (v % 10)
}

pub const fn bcd_to_bin(v: u8) -> u8 {
    (v >> 4) * 10 + (v & 0x0f)
}

pub const fn lba_to_bcd_msf(lba: u32) -> [u8; 3] {
    let mut f = lba + 150;
    let frame = (f % 75) as u8;
    f /= 75;
    let sec = (f % 60) as u8;
    f /= 60;
    let min = (f % 100) as u8;
    [bin_to_bcd(min), bin_to_bcd(sec), bin_to_bcd(frame)]
}
