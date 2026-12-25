//! Plain no_std state snapshot shared between the game source and the host's
//! structured agent I/O server. Agents can inspect this without screenshots
//! and step the game deterministically through pad/mouse actions.

#![no_std]

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Item {
    pub item: u8,
    pub count: u8,
    pub durability: u16,
}

pub const INV_SLOTS: usize = 36;

#[derive(Clone, Copy)]
pub struct Snapshot {
    pub frame: u32,
    pub in_world: bool,
    pub menu: u8,
    pub menu_sel: u32,
    /// Player feet centre in world units and block coordinates.
    pub px: i32,
    pub py: i32,
    pub pz: i32,
    pub bx: i32,
    pub by: i32,
    pub bz: i32,
    pub yaw: u16,
    pub pitch: i16,
    pub health: i32,
    pub food: i32,
    pub air: i32,
    /// bit0 on_ground, bit1 fly, bit2 sneaking, bit3 sprinting,
    /// bit4 creative, bit5 peaceful
    pub flags: u32,
    pub selected: u8,
    pub xp: i32,
    pub day: u32,
    pub dimension: u8,
    pub slots: [Item; INV_SLOTS],
    /// Active inventory/container grid cursor.
    pub page: u8,
    pub cur_x: u8,
    pub cur_y: u8,
    pub carry: Item,
    pub craft_col: u8,
    pub craft_tier: u8,
    pub opt_page: u32,
    pub opt_cursor: u32,
}

impl Snapshot {
    pub const fn new() -> Self {
        Self {
            frame: 0,
            in_world: false,
            menu: 0,
            menu_sel: 0,
            px: 0,
            py: 0,
            pz: 0,
            bx: 0,
            by: 0,
            bz: 0,
            yaw: 0,
            pitch: 0,
            health: 0,
            food: 0,
            air: 0,
            flags: 0,
            selected: 0,
            xp: 0,
            day: 0,
            dimension: 0,
            slots: [Item {
                item: 0,
                count: 0,
                durability: 0,
            }; INV_SLOTS],
            page: 0,
            cur_x: 0,
            cur_y: 0,
            carry: Item {
                item: 0,
                count: 0,
                durability: 0,
            },
            craft_col: 0,
            craft_tier: 0,
            opt_page: 0,
            opt_cursor: 0,
        }
    }
}

impl Default for Snapshot {
    fn default() -> Self {
        Self::new()
    }
}
