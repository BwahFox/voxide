//! Sign text slots, byte-compatible with game/src/sign.rs (save version 19+).

pub const MAX_SIGNS: usize = crate::bstate::SIGN_STATES as usize;
pub const LINE_CHARS: usize = 16;
pub const LINES: usize = 4;
pub const MAX_TEXT: usize = LINE_CHARS * LINES;

#[derive(Clone)]
pub struct Signs {
    used: u16,
    lens: [u8; MAX_SIGNS],
    texts: [[u8; MAX_TEXT]; MAX_SIGNS],
}

impl Signs {
    pub const fn new() -> Self {
        Self {
            used: 0,
            lens: [0; MAX_SIGNS],
            texts: [[0; MAX_TEXT]; MAX_SIGNS],
        }
    }
    pub fn clear(&mut self) {
        self.used = 0;
    }
    pub fn room(&self) -> bool {
        self.used != u16::MAX
    }
    pub fn alloc(&mut self) -> Option<u8> {
        for i in 0..MAX_SIGNS {
            if self.used & (1u16 << i) == 0 {
                self.used |= 1u16 << i;
                self.lens[i] = 0;
                self.texts[i] = [0; MAX_TEXT];
                return Some(i as u8);
            }
        }
        None
    }
    pub fn free_slot(&mut self, slot: u8) {
        if (slot as usize) < MAX_SIGNS {
            self.used &= !(1u16 << slot);
        }
    }
    pub fn set(&mut self, slot: u8, text: &[u8]) {
        let s = slot as usize;
        if s >= MAX_SIGNS {
            return;
        }
        let n = text.len().min(MAX_TEXT);
        self.used |= 1u16 << s;
        self.lens[s] = n as u8;
        self.texts[s] = [0; MAX_TEXT];
        self.texts[s][..n].copy_from_slice(&text[..n]);
    }
    pub fn get(&self, slot: u8) -> Option<&[u8]> {
        let s = slot as usize;
        if s >= MAX_SIGNS || self.lens[s] as usize > MAX_TEXT {
            return None;
        }
        Some(&self.texts[s][..self.lens[s] as usize])
    }
    pub fn encode(&self, out: &mut [u8]) -> usize {
        let mut n = 0usize;
        for i in 0..MAX_SIGNS {
            if self.used & (1u16 << i) != 0 {
                n += 1;
            }
        }
        if out.is_empty() {
            return 0;
        }
        out[0] = n as u8;
        let mut at = 1usize;
        for i in 0..MAX_SIGNS {
            if self.used & (1u16 << i) != 0 {
                let len = (self.lens[i] as usize).min(MAX_TEXT);
                if at + 2 + len > out.len() {
                    break;
                }
                out[at] = i as u8;
                out[at + 1] = len as u8;
                out[at + 2..at + 2 + len].copy_from_slice(&self.texts[i][..len]);
                at += 2 + len;
            }
        }
        at
    }
    pub fn validate(src: &[u8]) -> Option<usize> {
        let count = *src.first()? as usize;
        if count > MAX_SIGNS {
            return None;
        }
        let mut at = 1usize;
        for _ in 0..count {
            let slot = *src.get(at)?;
            let len = *src.get(at + 1)? as usize;
            if slot as usize >= MAX_SIGNS || len > MAX_TEXT {
                return None;
            }
            let end = at + 2 + len;
            if end > src.len() {
                return None;
            }
            at = end;
        }
        Some(at)
    }
    pub fn decode(&mut self, src: &[u8]) {
        self.clear();
        let Some(_n) = Self::validate(src) else {
            return;
        };
        let count = src[0] as usize;
        let mut at = 1usize;
        for _ in 0..count {
            let slot = src[at] as usize;
            let len = src[at + 1] as usize;
            self.used |= 1u16 << slot;
            self.lens[slot] = len as u8;
            self.texts[slot] = [0; MAX_TEXT];
            self.texts[slot][..len].copy_from_slice(&src[at + 2..at + 2 + len]);
            at += 2 + len;
        }
    }
}

impl Default for Signs {
    fn default() -> Self {
        Self::new()
    }
}
