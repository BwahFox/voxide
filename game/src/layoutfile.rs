//! Binary format of one frozen VoXide UI layout revision (`LAYOUT<n>.DAT`).
//!
//! A layout revision freezes everything the creative inventory and crafting
//! menu walk with the D-pad: the inventory tabs and their item order, the
//! furnace's item list, and the crafting recipe order, tabs and definitions.
//! The tables live in the disc root as `LAYOUT0.DAT`, `LAYOUT1.DAT`, ... and
//! the game reads only the revision a recording or demo names into scratch
//! RAM. Plain data and no dependencies, so host tools can include it as is.
//!
//! All integers are little-endian. The file is fixed size so a loader can
//! copy one revision in two CD sectors.

/// File magic.
pub const MAGIC: [u8; 4] = *b"VXLY";
/// Current layout-file format version.
pub const FORMAT: u16 = 1;
/// Inventory tabs (BLOCKS, ITEMS, FOOD, MATERIALS).
pub const TAB_COUNT: usize = 4;
/// Crafting-menu tabs (BLOCKS, GEAR, ITEMS, FOOD).
pub const CRAFT_TAB_COUNT: usize = 4;
/// All inventory-catalogue entries in one file (item ids 1..=127).
pub const MAX_CATALOG: usize = 128;
/// Furnace UI item-list entries.
pub const MAX_FURNACE: usize = 16;
/// Crafting recipes in one layout revision.
pub const MAX_RECIPES: usize = 96;
/// Fixed label bytes per recipe (15 ASCII chars plus NUL).
pub const LABEL_LEN: usize = 16;
/// Encoded recipe record size.
pub const RECIPE_REC: usize = 10;
/// Highest layout revision a file name can carry (`LAYOUT0.DAT`..`LAYOUT99.DAT`).
pub const MAX_LAYOUT_ID: u8 = 100;

const OFF_FORMAT: usize = 4;
const OFF_ID: usize = 6;
const OFF_TAB_COUNTS: usize = 8;
const OFF_TAB_TILES: usize = 12;
const OFF_TAB_KINDS: usize = 16;
const OFF_CRAFT_TILES: usize = 20;
const OFF_CRAFT_KINDS: usize = 24;
const OFF_FURNACE_COUNT: usize = 28;
const OFF_RECIPE_COUNT: usize = 29;
const OFF_TAB_ITEMS: usize = 32;
const OFF_FURNACE_ITEMS: usize = OFF_TAB_ITEMS + MAX_CATALOG;
const OFF_RECIPES: usize = OFF_FURNACE_ITEMS + MAX_FURNACE;
const OFF_LABELS: usize = OFF_RECIPES + MAX_RECIPES * RECIPE_REC;
/// Exact file length: two 2048-byte CD sectors.
pub const FILE_LEN: usize = OFF_LABELS + MAX_RECIPES * LABEL_LEN;

/// One crafting recipe as a layout revision freezes it. The label lives
/// separately in the file's fixed label table.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RecipeRec {
    pub in_item: [u8; 2],
    pub in_qty: [u16; 2],
    pub n_in: u8,
    pub out: u8,
    pub out_qty: u16,
    /// Crafting-menu tab index (`0..CRAFT_TAB_COUNT`).
    pub tab: u8,
}

const _: () = assert!(FILE_LEN == 2672);
const _: () = assert!(FILE_LEN > 2048 && FILE_LEN <= 4096);

#[inline]
fn get_u16(buf: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([buf[at], buf[at + 1]])
}

#[cfg(not(target_arch = "mips"))]
#[inline]
fn put_u16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

/// Layout revision id in a file, or None when it is not a valid layout file.
pub fn id(buf: &[u8]) -> Option<u8> {
    validate(buf).then(|| buf[OFF_ID])
}

/// Validate a complete layout file against the current format.
pub fn validate(buf: &[u8]) -> bool {
    if buf.len() != FILE_LEN || buf[..4] != MAGIC {
        return false;
    }
    if get_u16(buf, OFF_FORMAT) != FORMAT {
        return false;
    }
    if buf[OFF_ID] >= MAX_LAYOUT_ID {
        return false;
    }
    if buf[7] != 0 || buf[30] != 0 || buf[31] != 0 {
        return false;
    }
    let mut total = 0usize;
    let mut t = 0;
    while t < TAB_COUNT {
        let n = buf[OFF_TAB_COUNTS + t] as usize;
        total += n;
        if total > MAX_CATALOG || buf[OFF_TAB_KINDS + t] as usize >= TAB_COUNT {
            return false;
        }
        t += 1;
    }
    let mut c = 0;
    while c < CRAFT_TAB_COUNT {
        if buf[OFF_CRAFT_KINDS + c] as usize >= CRAFT_TAB_COUNT {
            return false;
        }
        c += 1;
    }
    let mut i = 0;
    while i < total {
        if buf[OFF_TAB_ITEMS + i] as usize >= 128 {
            return false;
        }
        i += 1;
    }
    let nf = buf[OFF_FURNACE_COUNT] as usize;
    if nf > MAX_FURNACE {
        return false;
    }
    i = 0;
    while i < nf {
        if buf[OFF_FURNACE_ITEMS + i] as usize >= 128 {
            return false;
        }
        i += 1;
    }
    let nr = buf[OFF_RECIPE_COUNT] as usize;
    if nr > MAX_RECIPES {
        return false;
    }
    i = 0;
    while i < nr {
        let Some(r) = recipe_at(buf, i) else {
            return false;
        };
        if r.n_in > 2 || r.tab as usize >= CRAFT_TAB_COUNT {
            return false;
        }
        if r.n_in >= 1 && r.in_item[0] as usize >= 128 && r.in_item[0] != 0 {
            return false;
        }
        if r.n_in == 2 && (r.in_item[1] as usize >= 128 || r.in_item[1] == 0) {
            return false;
        }
        let label = &buf[OFF_LABELS + i * LABEL_LEN..OFF_LABELS + (i + 1) * LABEL_LEN];
        let mut nul = false;
        let mut k = 0;
        while k < LABEL_LEN {
            let b = label[k];
            if b == 0 {
                nul = true;
                k += 1;
                while k < LABEL_LEN {
                    if label[k] != 0 {
                        return false;
                    }
                    k += 1;
                }
                break;
            }
            if !(0x20..0x7F).contains(&b) {
                return false;
            }
            k += 1;
        }
        if !nul {
            return false;
        }
        i += 1;
    }
    true
}

/// Number of items in inventory tab `tab`.
#[cfg(not(target_arch = "mips"))]
pub fn tab_count(buf: &[u8], tab: usize) -> usize {
    if tab < TAB_COUNT {
        buf[OFF_TAB_COUNTS + tab] as usize
    } else {
        0
    }
}

/// The item ids of inventory tab `tab`, in frozen catalogue order.
pub fn tab_items(buf: &[u8], tab: usize) -> &[u8] {
    if tab >= TAB_COUNT {
        return &[];
    }
    let mut start = 0usize;
    let mut t = 0;
    while t < tab {
        start += buf[OFF_TAB_COUNTS + t] as usize;
        t += 1;
    }
    let n = buf[OFF_TAB_COUNTS + tab] as usize;
    &buf[OFF_TAB_ITEMS + start..OFF_TAB_ITEMS + start + n]
}

pub fn tab_tile(buf: &[u8], tab: usize) -> u8 {
    buf[OFF_TAB_TILES + tab.min(TAB_COUNT - 1)]
}

pub fn tab_kind(buf: &[u8], tab: usize) -> u8 {
    buf[OFF_TAB_KINDS + tab.min(TAB_COUNT - 1)]
}

pub fn craft_tab_tile(buf: &[u8], tab: usize) -> u8 {
    buf[OFF_CRAFT_TILES + tab.min(CRAFT_TAB_COUNT - 1)]
}

pub fn craft_tab_kind(buf: &[u8], tab: usize) -> u8 {
    buf[OFF_CRAFT_KINDS + tab.min(CRAFT_TAB_COUNT - 1)]
}

pub fn furnace_count(buf: &[u8]) -> usize {
    buf[OFF_FURNACE_COUNT] as usize
}

pub fn furnace_items(buf: &[u8]) -> &[u8] {
    &buf[OFF_FURNACE_ITEMS..OFF_FURNACE_ITEMS + furnace_count(buf)]
}

pub fn recipe_count(buf: &[u8]) -> usize {
    buf[OFF_RECIPE_COUNT] as usize
}

pub fn recipe_at(buf: &[u8], i: usize) -> Option<RecipeRec> {
    if i >= recipe_count(buf) || i >= MAX_RECIPES {
        return None;
    }
    let p = OFF_RECIPES + i * RECIPE_REC;
    let flags = buf[p + 9];
    Some(RecipeRec {
        in_item: [buf[p], buf[p + 1]],
        in_qty: [get_u16(buf, p + 2), get_u16(buf, p + 4)],
        n_in: flags & 3,
        out: buf[p + 6],
        out_qty: get_u16(buf, p + 7),
        tab: (flags >> 2) & 3,
    })
}

pub fn recipe_label(buf: &[u8], i: usize) -> Option<&str> {
    if i >= recipe_count(buf) || i >= MAX_RECIPES {
        return None;
    }
    let at = OFF_LABELS + i * LABEL_LEN;
    let bytes = &buf[at..at + LABEL_LEN];
    let mut n = 0;
    while n < bytes.len() && bytes[n] != 0 {
        n += 1;
    }
    core::str::from_utf8(&bytes[..n]).ok()
}

/// Build one layout file from a parsed host-side descriptor.
#[cfg(not(target_arch = "mips"))]
pub struct Builder {
    buf: [u8; FILE_LEN],
    tab_idx: usize,
    tab_used: usize,
    furnace_set: bool,
    recipe_idx: usize,
}

#[cfg(not(target_arch = "mips"))]
impl Builder {
    pub fn new(id: u8) -> Option<Self> {
        if id >= MAX_LAYOUT_ID {
            return None;
        }
        let mut buf = [0u8; FILE_LEN];
        buf[..4].copy_from_slice(&MAGIC);
        put_u16(&mut buf, OFF_FORMAT, FORMAT);
        buf[OFF_ID] = id;
        Some(Self {
            buf,
            tab_idx: 0,
            tab_used: 0,
            furnace_set: false,
            recipe_idx: 0,
        })
    }

    pub fn add_tab(&mut self, kind: u8, tile: u8, items: &[u8]) -> bool {
        if self.tab_idx >= TAB_COUNT
            || kind as usize >= TAB_COUNT
            || self.tab_used + items.len() > MAX_CATALOG
            || items.is_empty()
        {
            return false;
        }
        self.buf[OFF_TAB_TILES + self.tab_idx] = tile;
        self.buf[OFF_TAB_KINDS + self.tab_idx] = kind;
        self.buf[OFF_TAB_COUNTS + self.tab_idx] = items.len() as u8;
        self.buf[OFF_TAB_ITEMS + self.tab_used..OFF_TAB_ITEMS + self.tab_used + items.len()]
            .copy_from_slice(items);
        self.tab_used += items.len();
        self.tab_idx += 1;
        true
    }

    pub fn set_craft_tab(&mut self, tab: usize, kind: u8, tile: u8) -> bool {
        if tab >= CRAFT_TAB_COUNT || kind as usize >= CRAFT_TAB_COUNT {
            return false;
        }
        self.buf[OFF_CRAFT_TILES + tab] = tile;
        self.buf[OFF_CRAFT_KINDS + tab] = kind;
        true
    }

    pub fn set_furnace(&mut self, items: &[u8]) -> bool {
        if self.furnace_set || items.len() > MAX_FURNACE {
            return false;
        }
        self.buf[OFF_FURNACE_COUNT] = items.len() as u8;
        self.buf[OFF_FURNACE_ITEMS..OFF_FURNACE_ITEMS + items.len()].copy_from_slice(items);
        self.furnace_set = true;
        true
    }

    pub fn add_recipe(&mut self, r: &RecipeRec, label: &str) -> bool {
        if self.recipe_idx >= MAX_RECIPES || label.len() >= LABEL_LEN {
            return false;
        }
        let p = OFF_RECIPES + self.recipe_idx * RECIPE_REC;
        self.buf[p] = r.in_item[0];
        self.buf[p + 1] = r.in_item[1];
        put_u16(&mut self.buf, p + 2, r.in_qty[0]);
        put_u16(&mut self.buf, p + 4, r.in_qty[1]);
        self.buf[p + 6] = r.out;
        put_u16(&mut self.buf, p + 7, r.out_qty);
        self.buf[p + 9] = (r.n_in & 3) | ((r.tab & 3) << 2);
        let lp = OFF_LABELS + self.recipe_idx * LABEL_LEN;
        self.buf[lp..lp + label.len()].copy_from_slice(label.as_bytes());
        self.buf[lp + label.len()] = 0;
        self.buf[OFF_RECIPE_COUNT] = (self.recipe_idx + 1) as u8;
        self.recipe_idx += 1;
        true
    }

    pub fn finish(self) -> Option<[u8; FILE_LEN]> {
        if self.tab_idx != TAB_COUNT || !self.furnace_set {
            return None;
        }
        validate(&self.buf).then_some(self.buf)
    }
}
