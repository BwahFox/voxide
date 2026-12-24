//! Slot-based item stacks and the player inventory model for the Minecraft-style
//! inventory redesign (see `docs/SLOT-INVENTORY.md`).
//!
//! This module is pure data and fixed-size logic with no heap and no PS1/PC
//! dependencies, so the host tests can compile it standalone. It is the shared
//! foundation for the later save v25 migration, gameplay and UI integration.
//!
//! Layout:
//! * `slots[0..9]`   hotbar
//! * `slots[9..36]`  main storage
//! * `armor[0..4]`   helmet, chestplate, leggings, boots
//! * `offhand`       single real stack
//!
//! Tools are real item ids in the reserved range just above the block-state
//! palette and below the recipe-output sentinels (`217..232`). They stay out of
//! the world-cell id space (`128..216`) and the sentinel space (`247..255`).

pub const AIR: u8 = 0;

pub const MAX_STACK: u8 = 64;
pub const HOTBAR_SLOTS: usize = 9;
pub const MAIN_SLOTS: usize = 27;
pub const INV_SLOTS: usize = HOTBAR_SLOTS + MAIN_SLOTS;
pub const ARMOR_SLOTS: usize = 4;

/// First free item id above the current block-state palette (`EXT0 128 +
/// EXT_USED 89 = 217`). Keep this in sync with `bstate`; `main.rs` has a
/// compile-time check.
pub const TOOL_ITEM_BASE: u8 = 217;
pub const TOOL_ITEM_COUNT: u8 = 16;

/// Tool classes, matching the existing TOOL_* order in main.rs.
pub const TOOL_NONE: u8 = 0;
pub const TOOL_PICK: u8 = 1;
pub const TOOL_AXE: u8 = 2;
pub const TOOL_SHOVEL: u8 = 3;
pub const TOOL_SWORD: u8 = 4;

/// Tool durability by tier, wood / stone / iron / diamond.
pub const TOOL_DUR: [u16; 5] = [0, 59, 131, 250, 1561];

const ARMOR0: u8 = 94;
const ARMOR_KINDS: u8 = 8;
/// Armor durability per piece (helmet, chestplate, leggings, boots), iron and
/// diamond.
pub const ARMOR_DUR: [[u16; 4]; 2] = [[165, 240, 225, 195], [363, 528, 495, 429]];

const BOW: u8 = 30;
const FISHING_ROD: u8 = 39;
const FLINT_STEEL: u8 = 76;
const POTION_AWKARD: u8 = 79;
const POTION_FIRE: u8 = 83;
/// Durable non-tool items: (item id, max uses).
pub const ITEM_DUR: [(u8, u16); 3] = [(BOW, 384), (FISHING_ROD, 64), (FLINT_STEEL, 64)];

/// The real item id for a tool class (1..4) and tier (1..4), or AIR when the
/// class/tier is none/invalid.
pub const fn tool_item(class: u8, tier: u8) -> u8 {
    if class < TOOL_PICK || class > TOOL_SWORD || tier == 0 || tier > 4 {
        AIR
    } else {
        TOOL_ITEM_BASE + (class - 1) * 4 + (tier - 1)
    }
}

/// `(class, tier)` for a tool item id, or None.
pub const fn tool_item_info(item: u8) -> Option<(u8, u8)> {
    if item < TOOL_ITEM_BASE || item >= TOOL_ITEM_BASE + TOOL_ITEM_COUNT {
        None
    } else {
        let n = item - TOOL_ITEM_BASE;
        Some((TOOL_PICK + n / 4, 1 + n % 4))
    }
}

pub const fn is_tool_item(item: u8) -> bool {
    item >= TOOL_ITEM_BASE && item < TOOL_ITEM_BASE + TOOL_ITEM_COUNT
}

pub const fn is_armor_item(item: u8) -> bool {
    item >= ARMOR0 && item < ARMOR0 + ARMOR_KINDS
}

/// `(tier, slot)` for an armor item id, or None.
pub const fn armor_item_info(item: u8) -> Option<(usize, usize)> {
    if !is_armor_item(item) {
        None
    } else {
        let k = (item - ARMOR0) as usize;
        Some((k / 4, k % 4))
    }
}

/// Whether `item` is an id that may appear in an inventory stack. Empty (`0`)
/// and block/item kinds `1..=127` are valid; block-state extension ids
/// `128..=216` and recipe-output sentinels `247..=255` are not.
pub const fn is_valid_item(item: u8) -> bool {
    item == AIR || item < 128 || is_tool_item(item)
}

const fn item_is_durable(item: u8) -> bool {
    if is_tool_item(item) {
        return true;
    }
    if is_armor_item(item) {
        return true;
    }
    let mut i = 0;
    while i < ITEM_DUR.len() {
        if ITEM_DUR[i].0 == item {
            return true;
        }
        i += 1;
    }
    false
}

/// Maximum stack size for an item id.
pub const fn item_max_stack(item: u8) -> u8 {
    if item == AIR || !is_valid_item(item) {
        return 0;
    }
    if is_tool_item(item) || is_armor_item(item) || item_is_durable(item) {
        return 1;
    }
    if item >= POTION_AWKARD && item <= POTION_FIRE {
        return 1;
    }
    MAX_STACK
}

/// Maximum uses for a durable item, 0 for a non-durable item.
pub const fn item_max_durability(item: u8) -> u16 {
    if let Some((_, tier)) = tool_item_info(item) {
        return TOOL_DUR[tier as usize];
    }
    if let Some((tier, slot)) = armor_item_info(item) {
        return ARMOR_DUR[tier][slot];
    }
    let mut i = 0;
    while i < ITEM_DUR.len() {
        if ITEM_DUR[i].0 == item {
            return ITEM_DUR[i].1;
        }
        i += 1;
    }
    0
}

/// One real inventory stack: item id, count, and remaining uses for durable
/// items. Size is pinned to 4 bytes for straightforward save records.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct ItemStack {
    pub item: u8,
    pub count: u8,
    pub durability: u16,
}

const _: () = assert!(core::mem::size_of::<ItemStack>() == 4);

impl ItemStack {
    pub const EMPTY: ItemStack = ItemStack {
        item: AIR,
        count: 0,
        durability: 0,
    };

    /// A fresh stack of `item`; durable items start at full durability.
    pub const fn new(item: u8, count: u8) -> Self {
        if item == AIR || count == 0 || !is_valid_item(item) {
            return Self::EMPTY;
        }
        let max = item_max_stack(item);
        let c = if count > max { max } else { count };
        Self {
            item,
            count: c,
            durability: if item_is_durable(item) {
                item_max_durability(item)
            } else {
                0
            },
        }
    }

    /// A stack with an explicit remaining durability. A durable item with zero
    /// remaining uses is treated as broken/empty; non-durable items ignore the
    /// argument.
    pub const fn with_durability(item: u8, count: u8, durability: u16) -> Self {
        if item == AIR || count == 0 || !is_valid_item(item) {
            return Self::EMPTY;
        }
        let max = item_max_stack(item);
        let c = if count > max { max } else { count };
        if item_is_durable(item) {
            let md = item_max_durability(item);
            if durability == 0 {
                return Self::EMPTY;
            }
            Self {
                item,
                count: c,
                durability: if durability > md { md } else { durability },
            }
        } else {
            Self {
                item,
                count: c,
                durability: 0,
            }
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.item == AIR || self.count == 0
    }

    pub const fn max_stack(&self) -> u8 {
        item_max_stack(self.item)
    }

    /// Whether two stacks can merge into one slot (same item; durable items are
    /// never stackable here, and stackable items carry durability 0).
    pub const fn matches(&self, other: &Self) -> bool {
        self.item == other.item
            && !self.is_empty()
            && !other.is_empty()
            && self.durability == other.durability
    }

    /// Add `n` items to this stack, returning the number that did not fit.
    pub fn add_count(&mut self, n: u16) -> u16 {
        if self.is_empty() || n == 0 {
            return n;
        }
        let max = self.max_stack() as u16;
        let cur = self.count as u16;
        let room = max.saturating_sub(cur);
        let take = if n < room { n } else { room };
        self.count = (cur + take) as u8;
        n - take
    }

    /// Remove up to `n` items from this stack into a new stack (same item and
    /// durability). This stack becomes empty when all are taken.
    pub fn split(&mut self, n: u8) -> Self {
        if self.is_empty() || n == 0 {
            return Self::EMPTY;
        }
        let take = if n > self.count { self.count } else { n };
        let out = Self {
            item: self.item,
            count: take,
            durability: self.durability,
        };
        self.count -= take;
        if self.count == 0 {
            self.item = AIR;
            self.durability = 0;
        }
        out
    }

    /// Take half of the stack (rounded up), matching the console slot-half
    /// action.
    pub fn split_half(&mut self) -> Self {
        let n = ((self.count as u16) + 1) / 2;
        self.split(n as u8)
    }

    /// Spend `uses` durability. Returns true when the item broke and the stack
    /// became empty. Non-durable items ignore this.
    pub fn damage(&mut self, uses: u16) -> bool {
        if self.is_empty() || uses == 0 || !item_is_durable(self.item) {
            return false;
        }
        let md = item_max_durability(self.item);
        if self.durability == 0 || self.durability > md {
            self.durability = md;
        }
        self.durability = self.durability.saturating_sub(uses);
        if self.durability == 0 {
            *self = Self::EMPTY;
            true
        } else {
            false
        }
    }

    /// Little-endian 4-byte save record form.
    pub fn to_bytes(self) -> [u8; 4] {
        let d = self.durability.to_le_bytes();
        [self.item, self.count, d[0], d[1]]
    }

    /// Decode a 4-byte save record; invalid ids/counts become empty rather
    /// than poisoning the inventory.
    pub fn from_bytes(b: [u8; 4]) -> Self {
        let d = u16::from_le_bytes([b[2], b[3]]);
        if b[0] == AIR || b[1] == 0 || !is_valid_item(b[0]) {
            Self::EMPTY
        } else if item_is_durable(b[0]) {
            Self::with_durability(b[0], b[1], d)
        } else {
            Self::new(b[0], b[1])
        }
    }
}

/// The player's real slot inventory: 9 hotbar + 27 storage, 4 armor stacks,
/// off-hand stack and selected hotbar index.
#[derive(Copy, Clone, Debug)]
pub struct SlotInventory {
    pub slots: [ItemStack; INV_SLOTS],
    pub armor: [ItemStack; ARMOR_SLOTS],
    pub offhand: ItemStack,
    pub selected: u8,
}

impl SlotInventory {
    pub const fn new() -> Self {
        Self {
            slots: [ItemStack::EMPTY; INV_SLOTS],
            armor: [ItemStack::EMPTY; ARMOR_SLOTS],
            offhand: ItemStack::EMPTY,
            selected: 0,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    pub fn set_selected(&mut self, index: usize) {
        self.selected = (index % HOTBAR_SLOTS) as u8;
    }

    pub fn selected_stack(&self) -> ItemStack {
        let i = (self.selected as usize) % HOTBAR_SLOTS;
        self.slots[i]
    }

    pub fn selected_stack_mut(&mut self) -> &mut ItemStack {
        let i = (self.selected as usize) % HOTBAR_SLOTS;
        &mut self.slots[i]
    }

    pub fn slot(&self, index: usize) -> ItemStack {
        if index < INV_SLOTS {
            self.slots[index]
        } else {
            ItemStack::EMPTY
        }
    }

    pub fn slot_mut(&mut self, index: usize) -> &mut ItemStack {
        &mut self.slots[if index < INV_SLOTS { index } else { 0 }]
    }

    /// Add a whole stack to the inventory: merge into matching existing stacks
    /// first (hotbar then storage), then fill empty slots in the same order.
    /// Returns the leftover stack that did not fit.
    pub fn add_stack(&mut self, mut stack: ItemStack) -> ItemStack {
        if stack.is_empty() {
            return ItemStack::EMPTY;
        }
        let max = stack.max_stack();
        let mut i = 0;
        while i < INV_SLOTS {
            if self.slots[i].matches(&stack) && self.slots[i].count < max {
                let left = self.slots[i].add_count(stack.count as u16) as u8;
                stack.count = left;
                if stack.count == 0 {
                    return ItemStack::EMPTY;
                }
            }
            i += 1;
        }
        i = 0;
        while i < INV_SLOTS {
            if self.slots[i].is_empty() {
                let room = if stack.count > max { max } else { stack.count };
                let out = ItemStack {
                    item: stack.item,
                    count: room,
                    durability: stack.durability,
                };
                self.slots[i] = out;
                stack.count -= room;
                if stack.count == 0 {
                    return ItemStack::EMPTY;
                }
            }
            i += 1;
        }
        stack
    }

    /// Number of `item` across the 36 main/hotbar slots (not armor/off-hand).
    pub fn count_item(&self, item: u8) -> u16 {
        if item == AIR {
            return 0;
        }
        let mut n = 0u16;
        let mut i = 0;
        while i < INV_SLOTS {
            if self.slots[i].item == item {
                n += self.slots[i].count as u16;
            }
            i += 1;
        }
        n
    }

    /// Remove up to `count` of `item` from the 36 main/hotbar slots (hotbar
    /// first). Returns how many were actually removed.
    pub fn remove_item(&mut self, item: u8, count: u16) -> u16 {
        if item == AIR || count == 0 {
            return 0;
        }
        let mut removed = 0u16;
        let mut i = 0;
        while i < INV_SLOTS && removed < count {
            if self.slots[i].item == item && !self.slots[i].is_empty() {
                let have = self.slots[i].count as u16;
                let take = if have < count - removed {
                    have
                } else {
                    count - removed
                };
                let _ = self.slots[i].split(take as u8);
                removed += take;
            }
            i += 1;
        }
        removed
    }
}

impl Default for SlotInventory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_and_armor_item_ids_are_valid_and_non_overlapping() {
        assert!(TOOL_ITEM_BASE as usize >= 217);
        assert!(TOOL_ITEM_BASE as usize + TOOL_ITEM_COUNT as usize <= 247);
        assert!(is_valid_item(AIR));
        assert!(is_valid_item(1));
        assert!(is_valid_item(127));
        assert!(!is_valid_item(128));
        assert!(!is_valid_item(216));
        assert!(is_valid_item(tool_item(TOOL_PICK, 1)));
        assert!(is_valid_item(tool_item(TOOL_SWORD, 4)));
        assert!(!is_valid_item(233));
        assert!(!is_valid_item(247));
        let mut seen = [false; 16];
        let mut c = TOOL_PICK;
        while c <= TOOL_SWORD {
            let mut t = 1;
            while t <= 4 {
                let id = tool_item(c, t);
                assert_eq!(tool_item_info(id), Some((c, t)));
                assert_eq!(item_max_stack(id), 1);
                assert_eq!(item_max_durability(id), TOOL_DUR[t as usize]);
                let k = (id - TOOL_ITEM_BASE) as usize;
                assert!(!seen[k]);
                seen[k] = true;
                t += 1;
            }
            c += 1;
        }
        assert_eq!(tool_item(TOOL_NONE, 1), AIR);
        assert_eq!(tool_item(TOOL_PICK, 5), AIR);
    }

    #[test]
    fn armor_durability_and_stack_limits() {
        for tier in 0..2 {
            for slot in 0..4 {
                let id = ARMOR0 + (tier * 4 + slot) as u8;
                assert!(is_armor_item(id));
                assert_eq!(armor_item_info(id), Some((tier, slot)));
                assert_eq!(item_max_stack(id), 1);
                assert_eq!(item_max_durability(id), ARMOR_DUR[tier][slot]);
            }
        }
        assert_eq!(item_max_stack(BOW), 1);
        assert_eq!(item_max_durability(BOW), 384);
        assert_eq!(item_max_stack(1), 64);
        assert_eq!(item_max_durability(1), 0);
        assert_eq!(item_max_stack(128), 0);
    }

    #[test]
    fn stack_add_split_and_clamp() {
        let mut s = ItemStack::new(1, 60);
        assert_eq!(s.count, 60);
        assert_eq!(s.add_count(10), 6);
        assert_eq!(s.count, 64);
        let half = s.split_half();
        assert_eq!(half.count, 32);
        assert_eq!(s.count, 32);
        let mut all = s.split(100);
        assert_eq!(all.count, 32);
        assert!(s.is_empty());
        assert!(all.add_count(1) == 0);
        assert_eq!(ItemStack::new(1, 200).count, 64);
        assert!(ItemStack::new(AIR, 1).is_empty());
        assert!(ItemStack::new(128, 1).is_empty());
    }

    #[test]
    fn durable_stack_damage_breaks_and_clears() {
        let mut p = ItemStack::new(tool_item(TOOL_PICK, 1), 1);
        assert_eq!(p.durability, 59);
        assert!(!p.damage(58));
        assert_eq!(p.durability, 1);
        assert!(p.damage(1));
        assert!(p.is_empty());
        let mut a = ItemStack::with_durability(ARMOR0, 1, 3);
        assert!(!a.damage(2));
        assert_eq!(a.durability, 1);
        assert!(a.damage(1));
        assert!(a.is_empty());
        let mut iron = ItemStack::new(1, 1);
        assert!(!iron.damage(5));
        assert_eq!(iron.count, 1);
    }

    #[test]
    fn save_record_round_trip_and_invalid_rejection() {
        let fresh = ItemStack::new(1, 23);
        assert_eq!(ItemStack::from_bytes(fresh.to_bytes()), fresh);
        let tool = ItemStack::with_durability(tool_item(TOOL_SWORD, 4), 1, 1234);
        assert_eq!(ItemStack::from_bytes(tool.to_bytes()), tool);
        assert!(ItemStack::from_bytes([0, 5, 0, 0]).is_empty());
        assert!(ItemStack::from_bytes([128, 5, 0, 0]).is_empty());
        assert!(ItemStack::from_bytes([tool_item(TOOL_PICK, 1), 1, 0, 0]).is_empty());
    }

    #[test]
    fn inventory_merges_fills_and_reports_leftover() {
        let mut inv = SlotInventory::new();
        assert!(inv.add_stack(ItemStack::new(1, 40)).is_empty());
        assert!(inv.add_stack(ItemStack::new(1, 30)).is_empty());
        assert_eq!(inv.slots[0].count, 64);
        assert_eq!(inv.slots[1].count, 6);
        assert!(inv.add_stack(ItemStack::new(2, 1)).is_empty());
        assert_eq!(inv.slots[2].item, 2);

        let mut full = SlotInventory::new();
        let mut i = 0;
        while i < INV_SLOTS {
            assert!(full.add_stack(ItemStack::new(1, 64)).is_empty());
            i += 1;
        }
        let left = full.add_stack(ItemStack::new(2, 5));
        assert_eq!(left.item, 2);
        assert_eq!(left.count, 5);
    }

    #[test]
    fn count_remove_selected_and_offhand_are_independent() {
        let mut inv = SlotInventory::new();
        assert!(inv.add_stack(ItemStack::new(3, 10)).is_empty());
        assert!(inv.add_stack(ItemStack::new(3, 5)).is_empty());
        assert!(inv.add_stack(ItemStack::new(4, 2)).is_empty());
        assert_eq!(inv.count_item(3), 15);
        assert_eq!(inv.remove_item(3, 12), 12);
        assert_eq!(inv.count_item(3), 3);
        assert_eq!(inv.remove_item(3, 10), 3);
        assert_eq!(inv.count_item(3), 0);

        inv.slots[0] = ItemStack::new(tool_item(TOOL_PICK, 2), 1);
        inv.set_selected(9); // wraps to 0
        assert_eq!(inv.selected_stack().item, tool_item(TOOL_PICK, 2));
        inv.offhand = ItemStack::new(22, 12);
        assert_eq!(inv.count_item(22), 0, "off-hand is not main storage");
        assert_eq!(inv.offhand.count, 12);
        inv.armor[0] = ItemStack::new(ARMOR0, 1);
        assert_eq!(inv.armor[0].durability, ARMOR_DUR[0][0]);
    }
}
