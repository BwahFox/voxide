//! Game loop, input, UI and gameplay for the PC port.

use crate::blocks;
use crate::card::CardFile;
use crate::font;
use crate::recipes;
use crate::render::{self, Fb, TileCache};
use crate::world::Pick;
use crate::inventory::{self, ItemStack};
use crate::save::{
    self, Chest, Furnace, Outcome, Player, WorldEntry, WorldSave,
};
use crate::sdl::{Event, SC_0, SC_1, SC_9, SC_A, SC_BACKSPACE, SC_C, SC_D, SC_DOWN, SC_E,
                 SC_DELETE, SC_ESCAPE, SC_F3, SC_F11, SC_G, SC_H, SC_LEFT, SC_LEFTBRACKET, SC_Q, SC_R, SC_RETURN,
                 SC_RIGHT, SC_RIGHTBRACKET, SC_S, SC_SPACE, SC_T, SC_TAB, SC_U, SC_UP, SC_V, SC_W,
                 SC_X};
use crate::signs::Signs;
use crate::world::World;
use crate::{bstate, edits::Edits, kind_of, mode, sdl, tex, AIR, ARMOR_POINTS,
            ARMOR_TOUGH, BLOCK, BLOCK_KINDS, CHEST, CRAFT_TABLE, DAY_LEN, EYE_HEIGHT, FURNACE,
            HOTBAR_VIS, MAX_FOOD, MAX_HEALTH, PLAYER_HALF_W, PLAYER_HEIGHT, SIGN, TOOL_DUR,
            TOOL_NONE, TOOL_PICK, TOOL_SWORD};
use psx_pad::{button, ActionBinding, ActionMap};
use psx_math::sincos::{cos_q12, sin_q12};
use psx_settings::Profile;

const MAX_AIR: i32 = crate::units::secs(15);
const EXH_POINT: i32 = 64_000;
const EXH_ATTACK: i32 = EXH_POINT / 10;
const EXH_BREAK: i32 = EXH_POINT / 200;
const EXH_REGEN: i32 = 6 * EXH_POINT;
const EXH_DAMAGE: i32 = EXH_POINT / 10;
const SPAWN_SATURATION: i32 = 500;
const REGEN_PERIOD: i32 = crate::units::java_ticks(80);
const REGEN_FAST: i32 = crate::units::java_ticks(10);
const FIRE_DURATION: i32 = crate::units::secs(15);
const FIRE_BLOCK_BURN: i32 = crate::units::java_ticks(160);
const HAZARD_FAST_CD: i32 = crate::units::ms(500);
const HAZARD_SLOW_CD: i32 = crate::units::secs(1);
const PLAYER_HURT_CD: i32 = crate::units::java_ticks(10);
const POTION_TIME: u16 = crate::units::secs(180) as u16;
const POTION_REGEN_TIME: u16 = crate::units::secs(45) as u16;
const REGEN_POTION_PERIOD: u16 = crate::units::java_ticks(50) as u16;
const MAX_EFFICIENCY: u8 = 3;
const ENCHANT_LEVELS: i32 = 3;
/// PC-only profile game_bytes slots (PS1 ignores bytes 3..7).
const GB_DISPLAY_SCALE: usize = 3;
const GB_FULLSCREEN: usize = 4;

const VOXIDE_ACTIONS: ActionMap<5> = ActionMap::new([
    ActionBinding::new(button::UP, 0),
    ActionBinding::new(button::DOWN, 0),
    ActionBinding::new(button::LEFT, 0),
    ActionBinding::new(button::RIGHT, 0),
    ActionBinding::new(button::CIRCLE, 0),
]);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScreenKind {
    Inventory,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    LoadList { from_title: bool },
    NewWorld,
    Settings { from_title: bool },
    Controls,
    Credits,
    World,
    Inventory,
    Chest(usize),
    Furnace(usize),
    Pause,
    SignEdit { slot: u8 },
    Jukebox,
    Dead,
    DemoList { from_title: bool },
    DemoBlocks {
        min: usize,
        max: usize,
        free: usize,
        snapshot_len: usize,
        chosen: usize,
    },
    RecordChoice { kind: u8 },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LoadErrorPc {
    Missing,
    Unreadable,
    NoCard,
}

#[derive(Clone)]
pub struct NewWorldOpts {
    pub creative: bool,
    pub flat: bool,
    pub sky: bool,
    pub peaceful: bool,
    pub name_text: String,
    pub seed_text: String,
    pub sel: usize,
}

impl Default for NewWorldOpts {
    fn default() -> Self {
        Self {
            creative: false,
            flat: false,
            sky: false,
            peaceful: false,
            name_text: String::new(),
            seed_text: String::new(),
            sel: 0,
        }
    }
}

pub struct CraftUi {
    pub sel: usize,
    pub tab: usize,
    pub hide: bool,
    pub at_bench: bool,
    pub scroll: usize,
}

/// Where the slot screen's carried stack came from.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InvSrc {
    None,
    Stock(usize),
    Armor(usize),
    Offhand,
    Grid(usize),
    Chest(usize),
    FurnIn,
    FurnFuel,
    FurnOut,
    Result,
    Catalogue(u8),
}

/// Per-screen slot cursor / carried stack state (the PC counterpart of PS1
/// inv.rs's static state; one Game owns one screen state).
pub struct InvUi {
    /// 0 storage, 1 player, 2 recipe book, 3.. creative catalogue tabs.
    pub page: u8,
    pub cat_page: usize,
    pub cur_x: usize,
    pub cur_y: usize,
    pub carry: ItemStack,
    pub carry_from: InvSrc,
    pub open_idx: usize,
    pub nav: [u16; 4],
}

impl InvUi {
    pub fn new() -> Self {
        Self {
            page: 0,
            cat_page: 0,
            cur_x: 0,
            cur_y: 0,
            carry: ItemStack::EMPTY,
            carry_from: InvSrc::None,
            open_idx: 0,
            nav: [0; 4],
        }
    }
    pub fn reset_cursor(&mut self) {
        self.cur_x = 0;
        self.cur_y = 0;
        self.nav = [0; 4];
    }
    pub fn clear_carry(&mut self) {
        self.carry = ItemStack::EMPTY;
        self.carry_from = InvSrc::None;
    }
}

pub struct Game {
    pub card_path: std::path::PathBuf,
    pub card: CardFile,
    pub settings: Profile<5, 0>,
    pub screen: Screen,
    pub world: World,
    pub save: WorldSave,
    pub has_world: bool,
    pub cur_slot: Option<u8>,
    pub owned: bool,
    pub save_format_ok: bool,
    pub settings_format_ok: bool,
    pub save_msg: String,
    pub settings_msg: String,
    pub toast: String,
    pub toast_t: u16,
    pub menu_sel: usize,
    pub load_entries: Vec<WorldEntry>,
    pub load_sel: usize,
    pub load_error: Option<String>,
    pub new_world: NewWorldOpts,
    pub craft: CraftUi,
    pub inv: InvUi,
    pub settings_sel: usize,
    /// PC display prefs: 0 = auto-fit window scale, 1..16 fixed integer scale.
    pub display_scale: u8,
    pub display_fullscreen: bool,
    pub pick: Pick,
    pub keys: std::collections::HashSet<i32>,
    pub mouse: [bool; 5],
    pub mouse_dx: i32,
    pub mouse_dy: i32,
    // gamepad runtime (raw SDL controller -> deadzoned axes + edges)
    pub pad_connected: bool,
    pad_cal: Option<[i16; 4]>,
    pad_move: [f32; 2],
    pad_look: [f32; 2],
    pad_attack: bool,
    pad_attack_prev: bool,
    pad_use: bool,
    pad_use_prev: bool,
    pad_jump: bool,
    pad_sneak: bool,
    pad_sprint: bool,
    pad_pick: bool,
    pad_pick_prev: bool,
    pad_buttons: u32,
    pad_prev_buttons: u32,
    pad_both_prev: bool,
    // simulation state
    pub xf: f32,
    pub yf: f32,
    pub zf: f32,
    pub vy: f32,
    pub on_ground: bool,
    pub jump_was_down: bool,
    pub sprint_tap: u16,
    pub fly_tap: u16,
    pub was_fwd: bool,
    pub mine_target: (i32, i32, i32),
    pub mine_progress: u32,
    pub mine_total: u32,
    pub mine_cool: u32,
    pub place_cool: u32,
    pub eat_cool: u32,
    pub dig_snd_t: u32,
    pub step_t: u32,
    pub walk_dist: f32,
    pub game_tick: u64,
    pub hurt_flash: u16,
    pub debug: bool,
    pub hud_hidden: bool,
    pub accum: f32,
    pub quit: bool,
    pub exit_to_desktop: bool,
    pub fps: u32,
    pub frame_count: u32,
    pub fps_t: f32,
    pub audio: crate::audio::Audio,
    pub sign_buf: [u8; 64],
    pub sign_len: usize,
    pub sign_row: usize,
    pub sign_col: usize,
    pub inv_at_bench_persist: bool,
    pub ui_scale_level: u8,
    pub sim: crate::sim::Sim,
    pub mouse_prev: [bool; 5],
    pub bow_kick: i32,
    pub swing: i32,
    pub fish_t: u16,
    pub music: crate::music::Music,
    pub music_clock: u64,
    pub jb_sel: usize,
    // 0.7.0 QOL runtime state (not saved)
    pub dirty: bool,
    pub load_armed: bool,
    pub last_death: Option<(u8, i32, i32, i32)>,
    pub death_toast_t: u16,
    pub sprint_latched: bool,
    pub sneak_latched: bool,
    pub riding: i8,
    pub load_delete_armed: bool,
    // VXDM demo runtime (recording/playback/attract).
    pub demo: crate::demo_run::DemoRun,
    pub demo_list: Vec<save::DemoEntry>,
    pub demo_sel: usize,
    pub demo_delete_armed: bool,
    pub demo_choice_sel: usize,
    pub demo_attract_loop: bool,
    pub demo_pending: Option<(crate::demo_run::AttractDemo, bool)>,
    pub demo_mouse_dx: i32,
    pub demo_mouse_dy: i32,
    pub demo_frame_tick: u32,
    pub title_notice: String,
    pub title_notice_t: u16,
    pub title_t: u32,
    pub load_from_title: bool,
    pub demo_pending_action: u8,
    pub title_vista_ready: bool,
    pub title_spawn: (i32, i32),
    pub demo_pending_buttons: u16,
    pub demo_hotbar_target: Option<usize>,
    pub new_world_error: bool,
    pub controls_page: u8,
    pub settings_page: u8,
}

impl Game {
    pub fn new(card_path: std::path::PathBuf) -> Result<Self, String> {
        let card = CardFile::open(card_path.clone()).map_err(|e| e.to_string())?;
        let mut settings = Profile::<5, 0>::new(VOXIDE_ACTIONS);
        let mut card_tmp = card;
        // Try loading the shared settings record (same file/format as PS1).
        if let Ok(loaded) =
            psx_settings::load::<_, 5, 0>(&mut card_tmp.card(), save::SETTINGS_FILE)
        {
            settings = loaded;
        } else {
            // Fresh card / no settings record: UI safe area defaults to 90%
            // (level 1) and both stick deadzones default to 60, matching PS1.
            settings.game_bytes[0] = 1;
            settings.move_deadzone = 60;
            settings.look_deadzone = 60;
        }
        if settings.game_bytes[2] > 1 {
            settings.game_bytes[2] = 0;
        }
        let mut audio = crate::audio::Audio::new();
        let mut music = crate::music::Music::new();
        music.set_volume(&mut audio, settings.music_volume as i32, 0);
        music.enter_title(&mut audio, 0);
        let ui_scale_level = settings.game_bytes[0].min(3);
        let display_scale = if settings.game_bytes[GB_DISPLAY_SCALE] > 16 {
            0
        } else {
            settings.game_bytes[GB_DISPLAY_SCALE]
        };
        let display_fullscreen = settings.game_bytes[GB_FULLSCREEN] == 1;
        let mut g = Self {
            card_path,
            card: card_tmp,
            settings,
            screen: Screen::Title,
            world: World::new(0, 0),
            save: WorldSave::new(Player::new_at(8 * BLOCK + 32, 40 * BLOCK, 8 * BLOCK + 32), 0, 8, 8),
            has_world: false,
            cur_slot: None,
            owned: false,
            save_format_ok: false,
            settings_format_ok: false,
            save_msg: String::new(),
            settings_msg: String::new(),
            toast: String::new(),
            toast_t: 0,
            menu_sel: 0,
            load_entries: Vec::new(),
            load_sel: 0,
            load_error: None,
            new_world: NewWorldOpts::default(),
            craft: CraftUi {
                sel: 0,
                tab: 0,
                hide: false,
                at_bench: false,
                scroll: 0,
            },
            inv: InvUi::new(),
            settings_sel: 0,
            display_scale,
            display_fullscreen,
            pick: Pick::NONE,
            keys: std::collections::HashSet::new(),
            mouse: [false; 5],
            mouse_dx: 0,
            mouse_dy: 0,
            pad_connected: false,
            pad_cal: None,
            pad_move: [0.0; 2],
            pad_look: [0.0; 2],
            pad_attack: false,
            pad_attack_prev: false,
            pad_use: false,
            pad_use_prev: false,
            pad_jump: false,
            pad_sneak: false,
            pad_sprint: false,
            pad_pick: false,
            pad_pick_prev: false,
            pad_buttons: 0,
            pad_prev_buttons: 0,
            pad_both_prev: false,
            xf: 0.0,
            yf: 0.0,
            zf: 0.0,
            vy: 0.0,
            on_ground: false,
            jump_was_down: false,
            sprint_tap: 0,
            fly_tap: 0,
            was_fwd: false,
            mine_target: (i32::MIN, i32::MIN, i32::MIN),
            mine_progress: 0,
            mine_total: 0,
            mine_cool: 0,
            place_cool: 0,
            eat_cool: 0,
            dig_snd_t: 0,
            step_t: 0,
            walk_dist: 0.0,
            game_tick: 0,
            hurt_flash: 0,
            debug: true,
            hud_hidden: false,
            accum: 0.0,
            quit: false,
            exit_to_desktop: false,
            fps: 0,
            frame_count: 0,
            fps_t: 0.0,
            audio,
            sign_buf: [0; 64],
            sign_len: 0,
            sign_row: 0,
            sign_col: 0,
            inv_at_bench_persist: false,
            ui_scale_level,
            sim: crate::sim::Sim::new(),
            mouse_prev: [false; 5],
            bow_kick: 0,
            swing: 0,
            fish_t: 0,
            music,
            music_clock: 0,
            jb_sel: 0,
            dirty: false,
            load_armed: false,
            last_death: None,
            death_toast_t: 0,
            sprint_latched: false,
            sneak_latched: false,
            riding: -1,
            load_delete_armed: false,
            demo: crate::demo_run::DemoRun::new(),
            demo_list: Vec::new(),
            demo_sel: 0,
            demo_delete_armed: false,
            demo_choice_sel: 0,
            demo_attract_loop: false,
            demo_pending: None,
            demo_mouse_dx: 0,
            demo_mouse_dy: 0,
            demo_frame_tick: 0,
            title_notice: String::new(),
            title_notice_t: 0,
            title_t: 0,
            load_from_title: true,
            demo_pending_action: 0,
            title_vista_ready: false,
            title_spawn: (8, 8),
            demo_pending_buttons: 0,
            demo_hotbar_target: None,
            new_world_error: false,
            controls_page: 0,
            settings_page: 0,
        };
        g.audio.mixer.set_volume(g.settings.sfx_volume as i32);
        Ok(g)
    }

    pub fn wants_mouse_capture(&self) -> bool {
        self.screen == Screen::World && !self.demo.playing()
    }
    pub fn wants_text_input(&self) -> bool {
        matches!(self.screen, Screen::SignEdit { .. } | Screen::NewWorld)
    }
    pub fn brightness(&self) -> i8 {
        self.settings.brightness.level()
    }
    /// PC-only option: render and present at 30 FPS instead of display refresh.
    pub fn fps_cap_30(&self) -> bool {
        self.settings.game_bytes[2] == 1
    }
    pub fn ui_scale(&self) -> f32 {
        match self.ui_scale_level {
            0 => 1.0,
            1 => 0.9,
            2 => 0.8,
            _ => 0.75,
        }
    }
    fn toast(&mut self, s: &str) {
        self.toast = s.to_string();
        self.toast_t = 140;
    }

    fn key_world_edge(&mut self, sc: i32) {
        let flags = self.settings.game_flags();
        if flags & (1 << 5) != 0 && (sc == sdl::SC_LCTRL || sc == sdl::SC_RCTRL) {
            self.sprint_latched = !self.sprint_latched;
        }
        if flags & (1 << 6) != 0 && (sc == sdl::SC_LSHIFT || sc == sdl::SC_RSHIFT) {
            self.sneak_latched = !self.sneak_latched;
        }
    }

    // --------------------------------------------------------------------
    // Events
    // --------------------------------------------------------------------
    pub fn handle_events(&mut self, events: &[Event]) {
        for ev in events {
            if self.demo.playing() {
                match ev {
                    Event::Quit => self.quit = true,
                    Event::Key { down: true, .. }
                    | Event::MouseButton { down: true, .. }
                    | Event::Wheel { .. } => self.demo.note_real_event(),
                    _ => {}
                }
                continue;
            }
            match ev {
                Event::Quit => self.quit = true,
                Event::Key { sc, down, shift, ctrl } => {
                    if *down {
                        let fresh = self.keys.insert(*sc);
                        if fresh && self.screen == Screen::World {
                            self.key_world_edge(*sc);
                        }
                        if fresh && self.demo.recording() {
                            use psx_pad::button;
                            match self.screen {
                                Screen::World => {
                                    if *sc == SC_E {
                                        self.demo_pending_buttons |= button::TRIANGLE;
                                    } else if *sc == SC_Q {
                                        self.demo_pending_buttons |= button::SELECT;
                                    } else if (SC_1..=SC_9).contains(&sc) {
                                        self.demo_hotbar_target = Some((*sc - SC_1) as usize);
                                    } else if *sc == SC_0 {
                                        self.demo_hotbar_target = Some(8);
                                    }
                                }
                                Screen::Inventory
                                | Screen::Chest(_)
                                | Screen::Furnace(_) => {
                                    let bit = match *sc {
                                        SC_UP | SC_W => Some(button::UP),
                                        SC_DOWN | SC_S => Some(button::DOWN),
                                        SC_LEFT | SC_A => Some(button::LEFT),
                                        SC_RIGHT | SC_D => Some(button::RIGHT),
                                        SC_RETURN | SC_SPACE => Some(button::CROSS),
                                        SC_Q | SC_ESCAPE => Some(button::CIRCLE),
                                        SC_X => Some(button::SQUARE),
                                        SC_T => Some(button::TRIANGLE),
                                        SC_TAB => Some(if *shift { button::L1 } else { button::R1 }),
                                        _ => None,
                                    };
                                    if let Some(b) = bit {
                                        self.demo_pending_buttons |= b;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if fresh && *sc == SC_F11 {
                            self.set_display_fullscreen(!self.display_fullscreen);
                            self.audio.play(self.audio.click());
                            continue;
                        }
                        self.on_key(*sc, *shift, *ctrl);
                    } else {
                        self.keys.remove(sc);
                    }
                }
                Event::Text(c) => self.on_text(*c),
                Event::MouseMove { dx, dy, .. } => {
                    if self.screen == Screen::World {
                        if self.demo.recording() {
                            self.demo_mouse_dx =
                                (self.demo_mouse_dx + *dx).clamp(-1024, 1024);
                            self.demo_mouse_dy =
                                (self.demo_mouse_dy + *dy).clamp(-1024, 1024);
                        } else {
                            self.look_mouse(*dx, *dy);
                        }
                    }
                }
                Event::MouseButton { button, down } => {
                    if (*button as usize) < self.mouse.len() {
                        self.mouse[*button as usize] = *down;
                    }
                }
                Event::Wheel { y } => {
                    if self.screen == Screen::World {
                        let cur = self.save.player.stock.selected as i32;
                        let n = HOTBAR_VIS as i32;
                        let ns = (cur - y.signum()).rem_euclid(n) as usize;
                        if self.demo.recording() {
                            self.demo_hotbar_target = Some(ns);
                        } else {
                            self.select_hotbar(ns);
                        }
                    }
                }
            }
        }
    }

    /// Consume one SDL gamepad snapshot: calibrate resting centres, apply the
    /// settings deadzones and turn button edges into the same semantic actions
    /// the keyboard/mouse screens already understand.
    pub fn update_pad(&mut self, raw: crate::sdl::PadRaw) {
        use crate::sdl::*;
        if !raw.connected {
            self.pad_connected = false;
            self.pad_move = [0.0; 2];
            self.pad_look = [0.0; 2];
            self.pad_attack = false;
            self.pad_use = false;
            self.pad_jump = false;
            self.pad_sneak = false;
            self.pad_sprint = false;
            self.pad_pick = false;
            self.pad_buttons = 0;
            self.pad_prev_buttons = 0;
            self.pad_both_prev = false;
            return;
        }
        self.pad_connected = true;
        if self.demo.playing() {
            // Real pad activity cancels demo playback; measure from the
            // captured resting centre so a slightly off-centre pad is ignored.
            if self.pad_cal.is_none() {
                let m = raw.axes[..4]
                    .iter()
                    .map(|a| (*a as i32).abs())
                    .max()
                    .unwrap_or(0);
                if m < 16000 {
                    self.pad_cal = Some([raw.axes[0], raw.axes[1], raw.axes[2], raw.axes[3]]);
                }
            }
            let cal = self.pad_cal.unwrap_or([0; 4]);
            let moved = (0..4).any(|i| {
                ((raw.axes[i] as i32) - (cal[i] as i32)).abs() > 15000
            });
            if raw.buttons != 0 || moved {
                self.demo.note_real_event();
            }
            return;
        }
        if self.pad_cal.is_none() {
            // A worn pad may rest off-centre; capture the first near-rest
            // sample (within half scale) as its centre, like PS1 demo cancel.
            let m = raw.axes[..4]
                .iter()
                .map(|a| (*a as i32).abs())
                .max()
                .unwrap_or(0);
            if m < 16000 {
                self.pad_cal = Some([raw.axes[0], raw.axes[1], raw.axes[2], raw.axes[3]]);
            }
        }
        let cal = self.pad_cal.unwrap_or([0; 4]);
        fn axis_pair(a: i16, b: i16, ca: i16, cb: i16, dz: u8) -> [f32; 2] {
            let x = ((a as i32 - ca as i32) as f32) * 127.0 / 32768.0;
            let y = ((b as i32 - cb as i32) as f32) * 127.0 / 32768.0;
            let mag = (x * x + y * y).sqrt();
            let d = dz.min(64) as f32;
            if mag <= d || mag <= 0.001 {
                return [0.0, 0.0];
            }
            let k = ((mag - d) / (127.0 - d).max(1.0)) / mag;
            [(x * k).clamp(-1.0, 1.0), (y * k).clamp(-1.0, 1.0)]
        }
        self.pad_move = axis_pair(
            raw.axes[PAD_AXIS_LEFTX],
            raw.axes[PAD_AXIS_LEFTY],
            cal[0],
            cal[1],
            self.settings.move_deadzone,
        );
        self.pad_look = axis_pair(
            raw.axes[PAD_AXIS_RIGHTX],
            raw.axes[PAD_AXIS_RIGHTY],
            cal[2],
            cal[3],
            self.settings.look_deadzone,
        );
        self.pad_attack = raw.axes[PAD_AXIS_TRIGGERRIGHT] > 12000;
        self.pad_use = raw.axes[PAD_AXIS_TRIGGERLEFT] > 12000;
        let b = raw.buttons;
        let pressed = b & !self.pad_prev_buttons;
        self.pad_prev_buttons = b;
        self.pad_buttons = b;
        self.pad_jump = raw.button(PAD_BUTTON_A);
        self.pad_sneak = raw.button(PAD_BUTTON_B);
        self.pad_sprint = raw.button(PAD_BUTTON_LEFTSTICK);
        self.pad_pick = raw.button(PAD_BUTTON_X) || raw.button(PAD_BUTTON_RIGHTSTICK);

        if self.screen == Screen::World {
            if pressed & (1 << PAD_BUTTON_Y) != 0 {
                self.on_key(SC_E, false, false);
            }
            if pressed & (1 << PAD_BUTTON_START) != 0 {
                self.on_key(SC_ESCAPE, false, false);
            }
            if pressed & (1 << PAD_BUTTON_BACK) != 0 {
                self.on_key(SC_Q, false, false);
            }
            let l1 = b & (1 << PAD_BUTTON_LEFTSHOULDER) != 0;
            let r1 = b & (1 << PAD_BUTTON_RIGHTSHOULDER) != 0;
            let both = l1 && r1;
            if both && !self.pad_both_prev {
                self.swap_offhand();
            } else if pressed & (1 << PAD_BUTTON_LEFTSHOULDER) != 0 {
                let cur = self.save.player.stock.selected as usize;
                self.select_hotbar((cur + inventory::HOTBAR_SLOTS - 1) % inventory::HOTBAR_SLOTS);
            } else if pressed & (1 << PAD_BUTTON_RIGHTSHOULDER) != 0 {
                let cur = self.save.player.stock.selected as usize;
                self.select_hotbar((cur + 1) % inventory::HOTBAR_SLOTS);
            }
            self.pad_both_prev = both;
            if pressed & (1 << PAD_BUTTON_LEFTSTICK) != 0
                && self.settings.game_flags() & (1 << 5) != 0
            {
                self.sprint_latched = !self.sprint_latched;
            }
        } else {
            self.pad_both_prev = false;
            if pressed & (1 << PAD_BUTTON_DPAD_UP) != 0 {
                self.on_key(SC_UP, false, false);
            }
            if pressed & (1 << PAD_BUTTON_DPAD_DOWN) != 0 {
                self.on_key(SC_DOWN, false, false);
            }
            if pressed & (1 << PAD_BUTTON_DPAD_LEFT) != 0 {
                self.on_key(SC_LEFT, false, false);
            }
            if pressed & (1 << PAD_BUTTON_DPAD_RIGHT) != 0 {
                self.on_key(SC_RIGHT, false, false);
            }
            if pressed & (1 << PAD_BUTTON_A) != 0 {
                self.on_key(SC_RETURN, false, false);
            }
            if pressed & (1 << PAD_BUTTON_B) != 0 {
                if matches!(
                    self.screen,
                    Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_)
                ) {
                    self.on_key(SC_Q, false, false);
                } else {
                    self.on_key(SC_ESCAPE, false, false);
                }
            }
            if pressed & (1 << PAD_BUTTON_X) != 0 {
                self.on_key(SC_X, false, false);
            }
            if pressed & (1 << PAD_BUTTON_Y) != 0 {
                self.on_key(SC_T, false, false);
            }
            if pressed & (1 << PAD_BUTTON_START) != 0 {
                if self.screen == Screen::Dead {
                    self.on_key(SC_RETURN, false, false);
                } else {
                    self.on_key(SC_ESCAPE, false, false);
                }
            }
            if pressed & (1 << PAD_BUTTON_LEFTSHOULDER) != 0 {
                self.on_key(SC_TAB, true, false);
            }
            if pressed & (1 << PAD_BUTTON_RIGHTSHOULDER) != 0 {
                self.on_key(SC_TAB, false, false);
            }
        }
    }

    fn look_mouse(&mut self, dx: i32, dy: i32) {
        let pct = self.settings.look_speed_percent as i32;
        let pct_y = if self.settings.game_bytes[1] == 0 {
            100
        } else {
            self.settings.game_bytes[1] as i32
        };
        let inv = self.settings.invert_y();
        let scale = 3.0 * pct as f32 / 100.0;
        let scale_y = 3.0 * pct_y as f32 / 100.0;
        let yaw_d = dx as f32 * scale;
        let pitch_d = dy as f32 * scale_y * if inv { 1.0 } else { -1.0 };
        let p = &mut self.save.player;
        let y = ((p.yaw as f32 + yaw_d).rem_euclid(4096.0)) as u16;
        p.yaw = y & 0x0FFF;
        p.pitch = ((p.pitch as f32 + pitch_d).clamp(-1024.0, 1024.0)) as i16;
    }

    fn select_hotbar(&mut self, idx: usize) {
        if idx < HOTBAR_VIS {
            self.save.player.stock.set_selected(idx);
            self.save.player.hotbar_sync();
        }
    }

    fn on_key(&mut self, sc: i32, shift: bool, _ctrl: bool) {
        match self.screen {
            Screen::Title => self.key_title(sc),
            Screen::LoadList { from_title } => self.key_load_list(sc, from_title),
            Screen::NewWorld => self.key_new_world(sc),
            Screen::Settings { from_title } => self.key_settings(sc, from_title),
            Screen::Controls => self.key_controls(sc),
            Screen::Credits => {
                if sc == SC_ESCAPE || sc == SC_RETURN || sc == SC_SPACE {
                    self.audio.play(self.audio.click());
                    self.screen = Screen::Title;
                }
            }
            Screen::World => self.key_world(sc),
            Screen::Inventory => self.key_inventory(sc, shift),
            Screen::Chest(_) => self.key_chest(sc),
            Screen::Furnace(_) => self.key_furnace(sc),
            Screen::Pause => self.key_pause(sc),
            Screen::SignEdit { slot } => self.key_sign(sc, slot),
            Screen::Jukebox => self.key_jukebox(sc),
            Screen::Dead => {
                if sc == SC_RETURN || sc == SC_SPACE {
                    self.respawn();
                }
            }
            Screen::DemoList { from_title } => self.key_demo_list(sc, from_title),
            Screen::DemoBlocks { min, max, chosen, .. } => {
                self.key_demo_blocks(sc, min, max, chosen)
            }
            Screen::RecordChoice { kind } => self.key_record_choice(sc, kind),
        }
    }

    fn on_text(&mut self, c: char) {
        match self.screen {
            Screen::NewWorld => {
                if self.new_world.sel == 0 {
                    let u = c.to_ascii_uppercase();
                    if (0x20..=0x7E).contains(&(u as u8)) && self.new_world.name_text.len() < 8 {
                        self.new_world.name_text.push(u);
                        self.new_world_error = false;
                    }
                } else if self.new_world.sel == 1 {
                    if c.is_ascii_digit() || (c == '-' && self.new_world.seed_text.is_empty()) {
                        if self.new_world.seed_text.len() < 11 {
                            self.new_world.seed_text.push(c);
                            self.new_world_error = false;
                        }
                    }
                }
            }
            Screen::SignEdit { .. } => {
                if c.is_ascii() && (0x20..=0x7E).contains(&(c as u8)) && self.sign_len < 64 {
                    if self.sign_col < 16 && self.sign_len < 64 {
                        let idx = self.sign_row * 16 + self.sign_col;
                        if idx < 64 {
                            self.sign_buf[idx] = c as u8;
                            self.sign_col += 1;
                            self.sign_len = self.sign_len.max(idx + 1);
                            if self.sign_col >= 16 {
                                self.sign_col = 0;
                                self.sign_row = (self.sign_row + 1).min(3);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // --------------------------------------------------------------------
    // Menu keys
    // --------------------------------------------------------------------
    fn key_title(&mut self, sc: i32) {
        let items = 5;
        if sc == SC_UP || sc == SC_W {
            self.menu_sel = (self.menu_sel + items - 1) % items;
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            self.menu_sel = (self.menu_sel + 1) % items;
            self.audio.play(self.audio.click());
        } else if sc == SC_RETURN || sc == SC_SPACE {
            self.audio.play(self.audio.confirm());
            match self.menu_sel {
                0 => {
                    self.open_load_list(true);
                }
                1 => self.screen = Screen::Controls,
                2 => {
                    self.settings_sel = 0;
                    self.settings_page = 0;
                    self.settings_msg.clear();
                    self.screen = Screen::Settings { from_title: true };
                }
                3 => self.screen = Screen::Credits,
                _ => {
                    let seed = self
                        .title_t
                        .wrapping_mul(2_654_435_761)
                        ^ self.music_clock as u32;
                    if let Some(choice) =
                        self.demo.pick_title_attract(seed, &mut self.card)
                    {
                        self.demo_pending = Some((choice, true));
                    } else if !crate::demo_run::DemoRun::disc_present() {
                        self.title_notice = "INSERT GAME DISC".into();
                        self.title_notice_t = 180;
                        self.audio.play(self.audio.click());
                    } else {
                        self.title_notice = "NO DEMOS AVAILABLE".into();
                        self.title_notice_t = 180;
                        self.audio.play(self.audio.click());
                    }
                }
            }
        } else if sc == SC_ESCAPE {
            self.quit = true;
        }
    }

    fn key_controls(&mut self, sc: i32) {
        if matches!(sc, SC_TAB | SC_LEFT | SC_A | SC_RIGHT | SC_D) {
            self.controls_page ^= 1;
            self.audio.play(self.audio.click());
        } else if sc == SC_ESCAPE || sc == SC_RETURN || sc == SC_SPACE {
            self.audio.play(self.audio.click());
            self.screen = Screen::Title;
        }
    }

    fn key_new_world(&mut self, sc: i32) {
        match sc {
            SC_UP | SC_W => {
                self.new_world.sel = (self.new_world.sel + 7) % 8;
                self.new_world_error = false;
                self.audio.play(self.audio.click());
            }
            SC_DOWN | SC_S => {
                self.new_world.sel = (self.new_world.sel + 1) % 8;
                self.new_world_error = false;
                self.audio.play(self.audio.click());
            }
            SC_LEFT | SC_A | SC_RIGHT | SC_D => {
                let left = sc == SC_LEFT || sc == SC_A;
                match self.new_world.sel {
                    3 => {
                        // NORMAL -> FLAT -> SKY ISLANDS -> NORMAL.
                        if left {
                            if self.new_world.flat {
                                self.new_world.flat = false;
                            } else if self.new_world.sky {
                                self.new_world.sky = false;
                                self.new_world.flat = true;
                            } else {
                                self.new_world.flat = false;
                                self.new_world.sky = true;
                            }
                        } else if self.new_world.flat {
                            self.new_world.flat = false;
                            self.new_world.sky = true;
                        } else if self.new_world.sky {
                            self.new_world.sky = false;
                        } else {
                            self.new_world.flat = true;
                        }
                    }
                    4 => self.new_world.peaceful = !self.new_world.peaceful,
                    5 => self.new_world.creative = !self.new_world.creative,
                    // Rows 0/1 (name/seed) use text input; row 2 world size is
                    // the supported endless streaming world.
                    _ => {}
                }
                self.new_world_error = false;
                self.audio.play(self.audio.click());
            }
            SC_BACKSPACE => {
                match self.new_world.sel {
                    0 => {
                        self.new_world.name_text.pop();
                    }
                    1 => {
                        self.new_world.seed_text.pop();
                    }
                    _ => {}
                }
                self.new_world_error = false;
            }
            SC_RETURN | SC_SPACE => {
                match self.new_world.sel {
                    2 | 3 | 4 | 5 => {
                        // Cross on a cycle row flips it, like the PS1 screen.
                        self.audio.play(self.audio.click());
                        match self.new_world.sel {
                            3 => {
                                if self.new_world.flat {
                                    self.new_world.flat = false;
                                    self.new_world.sky = true;
                                } else if self.new_world.sky {
                                    self.new_world.sky = false;
                                } else {
                                    self.new_world.flat = true;
                                }
                            }
                            4 => self.new_world.peaceful = !self.new_world.peaceful,
                            5 => self.new_world.creative = !self.new_world.creative,
                            _ => {}
                        }
                    }
                    6 => {
                        if !self.new_world.seed_text.is_empty()
                            && self.new_world.seed_text.parse::<i32>().is_err()
                        {
                            self.new_world_error = true;
                            self.audio.play(self.audio.click());
                        } else {
                            self.audio.play(self.audio.confirm());
                            self.start_new_world();
                        }
                    }
                    7 => {
                        self.audio.play(self.audio.click());
                        self.load_entries = save::worlds(&mut self.card);
                        self.load_sel = 0;
                        self.screen = Screen::LoadList {
                            from_title: self.load_from_title,
                        };
                    }
                    _ => {}
                }
            }
            SC_ESCAPE => {
                self.audio.play(self.audio.click());
                self.load_entries = save::worlds(&mut self.card);
                self.load_sel = 0;
                self.screen = Screen::LoadList {
                    from_title: self.load_from_title,
                };
            }
            _ => {}
        }
    }

    fn key_load_list(&mut self, sc: i32, from_title: bool) {
        let n = self.load_entries.len() + 1; // row 0 = CREATE NEW WORLD
        if sc == SC_UP || sc == SC_W {
            if n > 0 {
                self.load_sel = (self.load_sel + n - 1) % n;
            }
            self.load_delete_armed = false;
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            if n > 0 {
                self.load_sel = (self.load_sel + 1) % n;
            }
            self.load_delete_armed = false;
            self.audio.play(self.audio.click());
        } else if sc == SC_RETURN || sc == SC_SPACE {
            self.audio.play(self.audio.confirm());
            if self.load_sel == 0 {
                self.new_world = NewWorldOpts::default();
                self.screen = Screen::NewWorld;
            } else if let Some(e) = self.load_entries.get(self.load_sel - 1) {
                let slot = e.slot;
                match self.load_slot(slot) {
                    Ok(()) => {
                        self.load_error = None;
                    }
                    Err(e) => {
                        self.load_error = Some(e.to_string());
                    }
                }
            }
        } else if sc == SC_C {
            if self.load_sel > 0 {
                if let Some(e) = self.load_entries.get(self.load_sel - 1) {
                    let slot = e.slot;
                    match save::copy_world(&mut self.card, slot) {
                        Ok(_) => {
                            self.load_error = None;
                            self.load_entries = save::worlds(&mut self.card);
                            self.load_sel = self
                                .load_sel
                                .min(self.load_entries.len().saturating_sub(1))
                                .max(1);
                            self.audio.play(self.audio.confirm());
                            self.toast = "COPIED".into();
                            self.toast_t = 100;
                        }
                        Err(e) => {
                            self.load_error = Some(e.to_string());
                            self.audio.play(self.audio.click());
                        }
                    }
                }
            }
        } else if sc == SC_DELETE {
            if self.load_sel > 0 {
                if !self.load_delete_armed {
                    self.load_delete_armed = true;
                    self.load_error = Some("PRESS DELETE AGAIN TO ERASE".into());
                    self.audio.play(self.audio.click());
                } else {
                    let slot = self.load_entries[self.load_sel - 1].slot;
                    match save::delete_world(&mut self.card, slot) {
                        Ok(()) => {
                            self.load_delete_armed = false;
                            self.load_error = None;
                            self.load_entries = save::worlds(&mut self.card);
                            self.load_sel = self
                                .load_sel
                                .min(self.load_entries.len().saturating_sub(1))
                                .max(0);
                            self.audio.play(self.audio.confirm());
                        }
                        Err(e) => {
                            self.load_delete_armed = false;
                            self.load_error = Some(e.to_string());
                            self.audio.play(self.audio.click());
                        }
                    }
                }
            }
        } else if sc == SC_T {
            self.audio.play(self.audio.click());
            self.open_demo_list(from_title);
        } else if sc == SC_ESCAPE {
            self.audio.play(self.audio.click());
            self.load_error = None;
            self.load_delete_armed = false;
            self.screen = if from_title {
                Screen::Title
            } else {
                Screen::Pause
            };
        }
    }

    fn key_pause(&mut self, sc: i32) {
        let items = 9;
        if sc == SC_UP || sc == SC_W {
            self.menu_sel = (self.menu_sel + items - 1) % items;
            self.load_armed = false;
            self.save_msg.clear();
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            self.menu_sel = (self.menu_sel + 1) % items;
            self.load_armed = false;
            self.save_msg.clear();
            self.audio.play(self.audio.click());
        } else if matches!(sc, SC_LEFT | SC_A | SC_RIGHT | SC_D) && self.menu_sel == 2 {
            if self.demo.recording() {
                self.save_msg = "LOCKED WHILE RECORDING".into();
                self.audio.play(self.audio.click());
            } else {
                mode::set_peaceful(!mode::peaceful());
                self.dirty = true;
                self.save.flags = mode::flags();
                self.save_msg = if mode::peaceful() {
                    "DIFFICULTY: PEACEFUL".into()
                } else {
                    "DIFFICULTY: NORMAL".into()
                };
                self.audio.play(self.audio.click());
            }
        } else if sc == SC_ESCAPE {
            self.load_armed = false;
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
        } else if sc == SC_RETURN || sc == SC_SPACE {
            // Card actions must end/save/discard an active recording first.
            if self.demo.recording() && matches!(self.menu_sel, 4 | 6 | 7) {
                self.demo_pending_action = match self.menu_sel {
                    4 => 1,
                    6 => 2,
                    _ => 3,
                };
                self.demo_choice_sel = 0;
                self.screen = Screen::RecordChoice { kind: 2 };
                self.audio.play(self.audio.click());
                return;
            }
            if matches!(self.menu_sel, 6 | 8) && self.dirty && !self.load_armed {
                self.load_armed = true;
                self.save_msg = "UNSAVED CHANGES - PRESS ENTER AGAIN".into();
                self.audio.play(self.audio.click());
                return;
            }
            self.audio.play(self.audio.confirm());
            self.pause_activate(self.menu_sel);
        }
    }

    fn pause_activate(&mut self, idx: usize) {
        match idx {
            0 => {
                self.menu_sel = 0;
                self.screen = Screen::World;
            }
            1 => {
                if self.demo.recording() {
                    self.save_msg = "LOCKED WHILE RECORDING".into();
                    self.audio.play(self.audio.click());
                } else {
                    self.settings_sel = 0;
                    self.settings_page = 0;
                    self.settings_msg.clear();
                    self.screen = Screen::Settings { from_title: false };
                }
            }
            2 => {
                if self.demo.recording() {
                    self.save_msg = "LOCKED WHILE RECORDING".into();
                    self.audio.play(self.audio.click());
                } else {
                    mode::set_peaceful(!mode::peaceful());
                    self.dirty = true;
                    self.save.flags = mode::flags();
                    self.save_msg = if mode::peaceful() {
                        "DIFFICULTY: PEACEFUL".into()
                    } else {
                        "DIFFICULTY: NORMAL".into()
                    };
                }
            }
            3 => self.screen = Screen::Controls,
            4 => {
                self.save_current(false);
            }
            5 => {
                if self.demo.recording() {
                    self.demo_choice_sel = 0;
                    self.screen = Screen::RecordChoice { kind: 0 };
                } else {
                    match self.start_record_flow() {
                        Ok(()) => {}
                        Err(e) => {
                            self.save_msg = e.into();
                            self.audio.play(self.audio.click());
                        }
                    }
                }
            }
            6 => {
                self.open_load_list(false);
            }
            7 => {
                if self.save_current(false) {
                    self.leave_to_title_direct();
                }
            }
            _ => self.exit_to_desktop = true,
        }
    }

    fn leave_to_title_direct(&mut self) {
        self.demo.reset_session();
        self.has_world = false;
        self.title_vista_ready = false;
        self.cur_slot = None;
        self.owned = false;
        self.screen = Screen::Title;
        self.menu_sel = 0;
        self.music.enter_title(&mut self.audio, self.music_clock);
    }

    fn open_demo_list(&mut self, from_title: bool) {
        self.demo_list.clear();
        let d = save::demos(&mut self.card);
        self.demo_list.extend_from_slice(&d.entries[..d.count]);
        self.demo_sel = 0;
        self.demo_delete_armed = false;
        self.load_error = None;
        self.screen = Screen::DemoList { from_title };
    }

    fn key_demo_list(&mut self, sc: i32, from_title: bool) {
        let n = self.demo_list.len();
        if sc == SC_UP || sc == SC_W {
            if n > 0 {
                self.demo_sel = (self.demo_sel + n - 1) % n;
            }
            self.demo_delete_armed = false;
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            if n > 0 {
                self.demo_sel = (self.demo_sel + 1) % n;
            }
            self.demo_delete_armed = false;
            self.audio.play(self.audio.click());
        } else if sc == SC_RETURN || sc == SC_SPACE {
            if let Some(e) = self.demo_list.get(self.demo_sel).copied() {
                if e.valid {
                    self.audio.play(self.audio.confirm());
                    if let Err(err) =
                        self.start_demo(crate::demo_run::AttractDemo::Card(e.slot), false)
                    {
                        self.load_error = Some(err.to_string());
                        self.audio.play(self.audio.click());
                    }
                } else {
                    self.audio.play(self.audio.click());
                }
            }
        } else if sc == SC_DELETE {
            if let Some(e) = self.demo_list.get(self.demo_sel).copied() {
                if !self.demo_delete_armed {
                    self.demo_delete_armed = true;
                    self.load_error = Some("PRESS DELETE AGAIN TO ERASE DEMO".into());
                    self.audio.play(self.audio.click());
                } else {
                    match save::delete_demo(&mut self.card, e.slot) {
                        Ok(()) => {
                            self.demo_delete_armed = false;
                            self.load_error = None;
                            self.open_demo_list(from_title);
                            self.audio.play(self.audio.confirm());
                        }
                        Err(err) => {
                            self.demo_delete_armed = false;
                            self.load_error = Some(err.to_string());
                            self.audio.play(self.audio.click());
                        }
                    }
                }
            }
        } else if sc == SC_ESCAPE || sc == SC_Q {
            self.audio.play(self.audio.click());
            self.demo_delete_armed = false;
            self.load_error = None;
            self.load_entries = save::worlds(&mut self.card);
            self.screen = Screen::LoadList { from_title };
        }
    }

    fn key_demo_blocks(&mut self, sc: i32, min: usize, max: usize, chosen: usize) {
        let mut c = chosen;
        if sc == SC_LEFT || sc == SC_A {
            if c > min {
                c -= 1;
                self.audio.play(self.audio.click());
            }
        } else if sc == SC_RIGHT || sc == SC_D {
            if c < max {
                c += 1;
                self.audio.play(self.audio.click());
            }
        } else if sc == SC_RETURN || sc == SC_SPACE {
            self.audio.play(self.audio.confirm());
            self.confirm_record_blocks(c);
            return;
        } else if sc == SC_ESCAPE || sc == SC_Q {
            self.audio.play(self.audio.click());
            crate::layout::reset();
            self.save_msg.clear();
            self.screen = Screen::Pause;
            return;
        }
        if let Screen::DemoBlocks { chosen: ref mut ch, .. } = self.screen {
            *ch = c;
        }
    }

    fn key_record_choice(&mut self, sc: i32, kind: u8) {
        let rows = if kind == 1 { 2 } else { 3 };
        if sc == SC_UP || sc == SC_W {
            self.demo_choice_sel = if self.demo_choice_sel == 0 {
                rows - 1
            } else {
                self.demo_choice_sel - 1
            };
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            self.demo_choice_sel = (self.demo_choice_sel + 1) % rows;
            self.audio.play(self.audio.click());
        } else if sc == SC_ESCAPE || sc == SC_Q {
            match kind {
                0 => {
                    self.audio.play(self.audio.click());
                    self.screen = Screen::World;
                }
                1 => {
                    self.audio.play(self.audio.click());
                    self.finish_recording(false);
                    self.screen = Screen::World;
                }
                _ => {
                    self.demo_pending_action = 0;
                    self.audio.play(self.audio.click());
                    self.screen = Screen::Pause;
                }
            }
        } else if sc == SC_RETURN || sc == SC_SPACE {
            self.audio.play(self.audio.confirm());
            match kind {
                0 => match self.demo_choice_sel {
                    0 => {
                        self.screen = Screen::World;
                    }
                    1 => {
                        self.finish_recording(true);
                        self.screen = Screen::Pause;
                    }
                    _ => {
                        self.finish_recording(false);
                        self.screen = Screen::Pause;
                    }
                },
                1 => {
                    let save_it = self.demo_choice_sel == 0;
                    self.finish_recording(save_it);
                    self.screen = Screen::World;
                }
                _ => match self.demo_choice_sel {
                    0 => {
                        self.finish_recording(true);
                        let act = self.demo_pending_action;
                        self.demo_pending_action = 0;
                        self.perform_pending_pause_action(act);
                    }
                    1 => {
                        self.finish_recording(false);
                        let act = self.demo_pending_action;
                        self.demo_pending_action = 0;
                        self.perform_pending_pause_action(act);
                    }
                    _ => {
                        self.demo_pending_action = 0;
                        self.screen = Screen::Pause;
                    }
                },
            }
        }
    }

    fn perform_pending_pause_action(&mut self, act: u8) {
        match act {
            1 => {
                self.screen = Screen::Pause;
                self.save_current(false);
            }
            2 => {
                self.open_load_list(false);
            }
            3 => {
                if self.save_current(false) {
                    self.leave_to_title_direct();
                } else {
                    self.screen = Screen::Pause;
                }
            }
            _ => {
                self.screen = Screen::Pause;
            }
        }
    }

    fn key_world(&mut self, sc: i32) {
        if sc == SC_ESCAPE {
            self.menu_sel = 0;
            self.save_msg.clear();
            self.screen = Screen::Pause;
            self.audio.play(self.audio.click());
            return;
        }
        if sc == SC_E {
            self.open_inventory(false);
            return;
        }
        if sc == SC_F3 {
            self.debug = !self.debug;
            return;
        }
        if sc == sdl::SC_F1 {
            self.hud_hidden = !self.hud_hidden;
            return;
        }
        if sc == sdl::SC_L {
            let lock = !mode::time_locked();
            mode::set_time_locked(lock);
            self.dirty = true;
            self.toast(if lock { "TIME LOCKED" } else { "TIME RUNNING" });
            return;
        }
        if sc == SC_Q {
            if self.key_held(sdl::SC_LSHIFT) || self.key_held(sdl::SC_RSHIFT) {
                self.drop_selected_stack();
            } else {
                self.drop_selected();
            }
            return;
        }
        if sc == SC_R {
            self.sort_hotbar();
            return;
        }
        // 1..9 hotbar
        if (SC_1..=SC_9).contains(&sc) {
            if self.demo.recording() {
                self.demo_hotbar_target = Some((sc - SC_1) as usize);
            } else {
                self.select_hotbar((sc - SC_1) as usize);
            }
            return;
        }
        if sc == SC_0 {
            if self.demo.recording() {
                self.demo_hotbar_target = Some(8);
            } else {
                self.select_hotbar(8);
            }
        }
    }

    // --------------------------------------------------------------------
    // Inventory helpers (real slot model)
    // --------------------------------------------------------------------
    fn drop_stack_at_player(&mut self, st: ItemStack, seed: u32) -> bool {
        if st.is_empty() {
            return false;
        }
        let (sy, cy) = (sin_q12(self.save.player.yaw), cos_q12(self.save.player.yaw));
        let p = &self.save.player;
        let wx = p.x + ((sy * 24) >> 12);
        let wz = p.z + ((cy * 24) >> 12);
        let wy = p.y + EYE_HEIGHT - 8;
        if self.sim.drops.len() >= 64 {
            return false;
        }
        let _ = (cy,);
        self.sim.spawn_stack_drop(wx, wy, wz, st, seed);
        self.dirty = true;
        true
    }

    fn drop_overflow_item(&mut self, item: u8, mut n: u16, durability: u16) {
        let item = if (item as usize) < BLOCK_KINDS {
            kind_of(item)
        } else if inventory::is_tool_item(item) {
            item
        } else {
            AIR
        };
        if item == AIR || n == 0 {
            return;
        }
        let max = inventory::item_max_stack(item) as u16;
        if max == 0 {
            return;
        }
        let p = &self.save.player;
        let (px, py, pz) = (p.x, p.y + EYE_HEIGHT - 8, p.z);
        let mut seed = item as u32 ^ ((n as u32) << 8) ^ ((durability as u32) << 16);
        while n > 0 {
            let take = n.min(max) as u8;
            let st = if durability > 0 {
                ItemStack::with_durability(item, take, durability)
            } else {
                ItemStack::new(item, take)
            };
            if self.sim.drops.len() >= 64 {
                break;
            }
            self.sim.spawn_stack_drop(px, py, pz, st, seed);
            n -= take as u16;
            seed = seed.wrapping_add(37);
        }
        self.dirty = true;
    }

    /// Central inventory gain: overflow drops at the player instead of
    /// vanishing when the 36-slot pack is full.
    fn give_item(&mut self, item: u8, n: u16) {
        if n == 0 {
            return;
        }
        let left = self.save.player.inv_give(item, n);
        if left > 0 {
            self.drop_overflow_item(item, left, 0);
        }
        self.save.player.hotbar_sync();
    }

    fn give_stack(&mut self, st: ItemStack) -> bool {
        if st.is_empty() {
            return true;
        }
        let left = self.save.player.inv_give_stack(st);
        self.save.player.hotbar_sync();
        if left.is_empty() {
            true
        } else {
            self.drop_stack_at_player(left, st.item as u32);
            false
        }
    }

    fn inv_count(&self, item: u8) -> u16 {
        self.save.player.inv_count(item)
    }

    fn held_item(&self) -> u8 {
        self.save.player.held_item()
    }

    fn held_tool(&self) -> (u8, u8) {
        self.save.player.held_tool()
    }

    fn inv_page_count(&self) -> usize {
        if mode::creative() {
            3 + crate::layoutfile::TAB_COUNT
        } else {
            3
        }
    }

    fn catalogue_items(tab: usize) -> &'static [u8] {
        crate::layout::tab_table(tab)
    }

    fn inv_storage_loc(cx: usize, cy: usize) -> Option<InvSrc> {
        if cx >= 9 {
            return None;
        }
        if cy < 3 {
            Some(InvSrc::Stock(9 + cy * 9 + cx))
        } else if cy == 3 {
            Some(InvSrc::Stock(cx))
        } else {
            None
        }
    }

    fn inv_player_loc(cx: usize, cy: usize) -> Option<InvSrc> {
        if cy == 0 && cx < 4 {
            Some(InvSrc::Armor(cx))
        } else if cy == 0 && cx == 4 {
            Some(InvSrc::Offhand)
        } else {
            None
        }
    }

    fn inv_catalogue_loc(&self, cx: usize, cy: usize) -> Option<InvSrc> {
        if cx >= 9 || cy >= 4 {
            return None;
        }
        let tab = self.inv.page as usize - 3;
        let table = Self::catalogue_items(tab);
        let idx = self.inv.cat_page * 36 + cy * 9 + cx;
        if idx < table.len() {
            Some(InvSrc::Catalogue(table[idx]))
        } else {
            None
        }
    }

    fn inv_chest_loc(cx: usize, cy: usize) -> Option<InvSrc> {
        if cx >= 9 {
            return None;
        }
        if cy < 3 {
            Some(InvSrc::Chest(cy * 9 + cx))
        } else if cy < 6 {
            Some(InvSrc::Stock(9 + (cy - 3) * 9 + cx))
        } else if cy == 6 {
            Some(InvSrc::Stock(cx))
        } else {
            None
        }
    }

    fn inv_furn_loc(cx: usize, cy: usize) -> Option<InvSrc> {
        if cy == 0 {
            match cx {
                2 => Some(InvSrc::FurnIn),
                4 => Some(InvSrc::FurnFuel),
                6 => Some(InvSrc::FurnOut),
                _ => None,
            }
        } else if cx < 9 && (1..=3).contains(&cy) {
            Some(InvSrc::Stock(9 + (cy - 1) * 9 + cx))
        } else if cy == 4 && cx < 9 {
            Some(InvSrc::Stock(cx))
        } else {
            None
        }
    }

    fn inv_loc(&self, src: crate::game::ScreenKind, cx: usize, cy: usize) -> Option<InvSrc> {
        let _ = src;
        match self.inv.page {
            0 => Self::inv_storage_loc(cx, cy),
            1 => Self::inv_player_loc(cx, cy),
            _ if self.inv.page >= 3 => self.inv_catalogue_loc(cx, cy),
            _ => None,
        }
    }

    fn inv_move_cursor(&mut self, dx: i32, dy: i32, rows: usize, chest: bool, furnace: bool) {
        let mut cx = self.inv.cur_x as i32;
        let mut cy = self.inv.cur_y as i32;
        let mut tries = 0;
        while tries < 9 * rows {
            cx = (cx + dx + 9) % 9;
            cy = (cy + dy + rows as i32) % rows as i32;
            let ok = if chest {
                Self::inv_chest_loc(cx as usize, cy as usize).is_some()
            } else if furnace {
                Self::inv_furn_loc(cx as usize, cy as usize).is_some()
            } else {
                self.inv_loc(ScreenKind::Inventory, cx as usize, cy as usize).is_some()
            };
            if ok {
                self.inv.cur_x = cx as usize;
                self.inv.cur_y = cy as usize;
                return;
            }
            tries += 1;
        }
    }

    fn inv_get_src(&self, src: InvSrc) -> ItemStack {
        match src {
            InvSrc::Stock(i) if i < inventory::INV_SLOTS => self.save.player.stock.slots[i],
            InvSrc::Armor(i) if i < inventory::ARMOR_SLOTS => self.save.player.stock.armor[i],
            InvSrc::Offhand => self.save.player.stock.offhand,
            InvSrc::Chest(s) if s < inventory::CHEST_SLOTS => self
                .save
                .chests
                .get(self.inv.open_idx)
                .map(|c| c.slots[s])
                .unwrap_or(ItemStack::EMPTY),
            InvSrc::FurnIn => self
                .save
                .furnaces
                .get(self.inv.open_idx)
                .map(|f| {
                    if f.input == AIR || f.input_n == 0 {
                        ItemStack::EMPTY
                    } else {
                        ItemStack::new(f.input, f.input_n.min(64) as u8)
                    }
                })
                .unwrap_or(ItemStack::EMPTY),
            InvSrc::FurnOut => self
                .save
                .furnaces
                .get(self.inv.open_idx)
                .map(|f| {
                    if f.output == AIR || f.output_n == 0 {
                        ItemStack::EMPTY
                    } else {
                        ItemStack::new(f.output, f.output_n.min(64) as u8)
                    }
                })
                .unwrap_or(ItemStack::EMPTY),
            _ => ItemStack::EMPTY,
        }
    }

    fn inv_set_src(&mut self, src: InvSrc, st: ItemStack) {
        match src {
            InvSrc::Stock(i) if i < inventory::INV_SLOTS => self.save.player.stock.slots[i] = st,
            InvSrc::Armor(i) if i < inventory::ARMOR_SLOTS => self.save.player.stock.armor[i] = st,
            InvSrc::Offhand => self.save.player.stock.offhand = st,
            InvSrc::Chest(s) if s < inventory::CHEST_SLOTS => {
                if let Some(c) = self.save.chests.get_mut(self.inv.open_idx) {
                    c.slots[s] = st;
                }
            }
            InvSrc::FurnIn => {
                if let Some(f) = self.save.furnaces.get_mut(self.inv.open_idx) {
                    if st.is_empty() {
                        f.input = AIR;
                        f.input_n = 0;
                        f.progress = 0;
                    } else {
                        f.input = st.item;
                        f.input_n = st.count as u16;
                    }
                }
            }
            InvSrc::FurnOut => {
                if let Some(f) = self.save.furnaces.get_mut(self.inv.open_idx) {
                    if st.is_empty() {
                        f.output = AIR;
                        f.output_n = 0;
                    } else {
                        f.output = st.item;
                        f.output_n = st.count as u16;
                    }
                }
            }
            _ => {}
        }
        self.save.player.hotbar_sync();
        self.dirty = true;
    }

    fn inv_drop_carry(&mut self) -> bool {
        let st = self.inv.carry;
        if st.is_empty() {
            return false;
        }
        let seed = st.item as u32
            ^ ((st.count as u32) << 8)
            ^ ((st.durability as u32) << 16);
        if self.drop_stack_at_player(st, seed) {
            self.inv.clear_carry();
            true
        } else {
            false
        }
    }

    fn inv_return_carry(&mut self) {
        let st = self.inv.carry;
        if st.is_empty() {
            return;
        }
        let from = self.inv.carry_from;
        if matches!(from, InvSrc::Catalogue(_)) {
            self.inv.clear_carry();
            return;
        }
        let cur = self.inv_get_src(from);
        if cur.is_empty()
            && !matches!(from, InvSrc::Result | InvSrc::FurnFuel | InvSrc::None)
            && from != InvSrc::FurnOut
        {
            self.inv_set_src(from, st);
            self.inv.clear_carry();
            return;
        }
        let left = self.save.player.stock.add_stack(st);
        if left.is_empty() {
            self.inv.clear_carry();
        } else {
            self.inv.carry = left;
        }
        self.save.player.hotbar_sync();
    }

    fn inv_cross(&mut self, src: InvSrc) {
        let mut slot = self.inv_get_src(src);
        let carry = self.inv.carry;
        if carry.is_empty() {
            if !slot.is_empty() {
                self.inv.carry = slot;
                self.inv.carry_from = src;
                self.inv_set_src(src, ItemStack::EMPTY);
                self.audio.play(12);
            }
            return;
        }
        if slot.is_empty() {
            self.inv_set_src(src, carry);
            self.inv.clear_carry();
        } else if slot.matches(&carry) && inventory::item_max_stack(slot.item) > 1 {
            let left = slot.add_count(carry.count as u16) as u8;
            self.inv_set_src(src, slot);
            if left == 0 {
                self.inv.clear_carry();
            } else {
                self.inv.carry.count = left;
            }
        } else {
            self.inv_set_src(src, carry);
            self.inv.carry = slot;
            self.inv.carry_from = src;
        }
        self.audio.play(12);
    }

    fn inv_square(&mut self, src: InvSrc, one: bool) {
        let mut slot = self.inv_get_src(src);
        let carry = self.inv.carry;
        if one {
            if !carry.is_empty() && (slot.is_empty() || slot.matches(&carry)) {
                let max = inventory::item_max_stack(slot.item) as u16;
                let room = max.saturating_sub(slot.count as u16);
                if room > 0 {
                    if slot.is_empty() {
                        slot = ItemStack {
                            item: carry.item,
                            count: 1,
                            durability: carry.durability,
                        };
                    } else {
                        slot.count += 1;
                    }
                    self.inv_set_src(src, slot);
                    let left = carry.count - 1;
                    if left == 0 {
                        self.inv.clear_carry();
                    } else {
                        self.inv.carry.count = left;
                    }
                    self.audio.play(12);
                }
            }
            return;
        }
        if carry.is_empty() {
            if !slot.is_empty() {
                let out = slot.split_half();
                self.inv_set_src(src, slot);
                self.inv.carry = out;
                self.inv.carry_from = src;
                self.audio.play(12);
            }
        } else {
            self.inv_square(src, true);
        }
    }

    fn inv_triangle_storage(&mut self, slot_idx: usize) {
        let st = self.save.player.stock.slots[slot_idx];
        if st.is_empty() {
            return;
        }
        self.save.player.stock.slots[slot_idx] = ItemStack::EMPTY;
        let (lo, hi) = if slot_idx < inventory::HOTBAR_SLOTS {
            (inventory::HOTBAR_SLOTS, inventory::INV_SLOTS)
        } else {
            (0, inventory::HOTBAR_SLOTS)
        };
        let left = inventory::add_stack_to_slots(
            &mut self.save.player.stock.slots[lo..hi],
            st,
        );
        if !left.is_empty() {
            self.save.player.stock.slots[slot_idx] = left;
        }
        self.save.player.hotbar_sync();
        self.dirty = true;
        self.audio.play(12);
    }

    fn inv_sort_hotbar(&mut self) {
        let sel_item = self.save.player.stock.selected_stack().item;
        let slots = &mut self.save.player.stock.slots[..inventory::HOTBAR_SLOTS];
        for a in 0..slots.len() {
            for b in (a + 1)..slots.len() {
                let ka = slots[a];
                let kb = slots[b];
                let swap = if ka.is_empty() {
                    !kb.is_empty()
                } else if kb.is_empty() {
                    false
                } else {
                    blocks::block_name(kb.item).as_bytes() < blocks::block_name(ka.item).as_bytes()
                };
                if swap {
                    slots.swap(a, b);
                }
            }
        }
        if sel_item != AIR {
            for i in 0..inventory::HOTBAR_SLOTS {
                if self.save.player.stock.slots[i].item == sel_item
                    && !self.save.player.stock.slots[i].is_empty()
                {
                    self.save.player.stock.set_selected(i);
                    break;
                }
            }
        }
        self.save.player.hotbar_sync();
        self.dirty = true;
        self.audio.play(self.audio.click());
    }

    fn inv_deposit_fuel(&mut self, one: bool) {
        let carry = self.inv.carry;
        if carry.is_empty() {
            return;
        }
        let f = furnace_fuel_smelts(carry.item);
        if f == 0 {
            return;
        }
        let n = if one { 1u16 } else { carry.count as u16 };
        if let Some(furn) = self.save.furnaces.get_mut(self.inv.open_idx) {
            furn.fuel = furn.fuel.saturating_add(f.saturating_mul(n));
        }
        let left = carry.count as u16 - n;
        if left == 0 {
            self.inv.clear_carry();
        } else {
            self.inv.carry.count = left as u8;
        }
        self.dirty = true;
        self.audio.play(12);
    }

    fn inv_move_ui(&mut self, sc: i32, shift: bool, chest: bool, furnace: bool) -> bool {
        let (dx, dy) = match sc {
            SC_UP | SC_W => (0, -1),
            SC_DOWN | SC_S => (0, 1),
            SC_LEFT | SC_A => (-1, 0),
            SC_RIGHT | SC_D => (1, 0),
            _ => return false,
        };
        let rows = if chest {
            7
        } else if furnace {
            5
        } else if self.inv.page == 0 || self.inv.page >= 3 {
            4
        } else {
            2
        };
        self.inv_move_cursor(dx, dy, rows, chest, furnace);
        self.audio.play(12);
        let _ = shift;
        true
    }

    fn key_inventory(&mut self, sc: i32, shift: bool) {
        if sc == SC_ESCAPE {
            self.inv_return_carry();
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
            return;
        }
        if self.inv.page == 2 {
            // PC recipe-book page (keyboard-driven, matching the old pocket
            // recipe list).
            if sc == SC_TAB {
                let pgs = self.inv_page_count();
                self.inv.page = if shift {
                    ((self.inv.page as usize + pgs - 1) % pgs) as u8
                } else {
                    ((self.inv.page as usize + 1) % pgs) as u8
                };
                self.inv.cat_page = 0;
                self.inv.reset_cursor();
                self.audio.play(self.audio.click());
                return;
            }
            if sc == SC_Q && !self.inv.carry.is_empty() {
                self.inv_drop_carry();
                return;
            }
            self.key_recipe_book(sc, shift);
            return;
        }
        // Slot pages (storage, player, creative catalogue).
        if sc == SC_TAB {
            let pgs = self.inv_page_count();
            self.inv.page = if shift {
                ((self.inv.page as usize + pgs - 1) % pgs) as u8
            } else {
                ((self.inv.page as usize + 1) % pgs) as u8
            };
            self.inv.cat_page = 0;
            self.inv.reset_cursor();
            self.audio.play(self.audio.click());
            return;
        }
        if self.inv.page >= 3 && (sc == SC_LEFTBRACKET || sc == SC_RIGHTBRACKET) {
            let tab = self.inv.page as usize - 3;
            let n = Self::catalogue_items(tab).len();
            let np = if n == 0 { 1 } else { (n + 35) / 36 };
            self.inv.cat_page = if sc == SC_RIGHTBRACKET {
                (self.inv.cat_page + 1) % np
            } else {
                (self.inv.cat_page + np - 1) % np
            };
            self.audio.play(self.audio.click());
            return;
        }
        if sc == SC_Q {
            if !self.inv.carry.is_empty() {
                self.inv_drop_carry();
                return;
            }
            self.inv_return_carry();
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
            return;
        }
        if sc == SC_R {
            self.inv_sort_hotbar();
            return;
        }
        if sc == SC_G {
            if self.equip_best_armor() {
                self.dirty = true;
                self.audio.play(self.audio.confirm());
                self.toast = "ARMOR EQUIPPED".into();
            } else {
                self.audio.play(self.audio.click());
                self.toast = "NOTHING TO WEAR".into();
            }
            self.toast_t = 100;
            return;
        }
        if sc == SC_U {
            if self.take_off_armor() {
                self.dirty = true;
                self.audio.play(self.audio.confirm());
                self.toast = "ARMOR REMOVED".into();
            }
            self.toast_t = 100;
            return;
        }
        if sc == SC_H {
            self.swap_offhand();
            self.dirty = true;
            self.audio.play(self.audio.click());
            return;
        }
        if sc == SC_V {
            self.cycle_weapon();
            self.dirty = true;
            self.audio.play(self.audio.click());
            return;
        }
        if self.inv_move_ui(sc, shift, false, false) {
            return;
        }
        let Some(src) = self.inv_loc(
            ScreenKind::Inventory,
            self.inv.cur_x,
            self.inv.cur_y,
        ) else {
            return;
        };
        let cross = sc == SC_RETURN || sc == SC_SPACE;
        let square = sc == SC_X;
        let triangle = sc == SC_T || (cross && shift);
        match src {
            InvSrc::Catalogue(item) => {
                if cross && self.inv.carry.is_empty() {
                    let max = inventory::item_max_stack(item);
                    if max > 0 {
                        self.inv.carry = ItemStack::new(item, max);
                        self.inv.carry_from = InvSrc::Catalogue(item);
                        self.audio.play(12);
                    }
                } else if triangle {
                    let max = inventory::item_max_stack(item);
                    if max > 0 {
                        let st = ItemStack::new(item, max);
                        let _ = self.give_stack(st);
                        self.audio.play(12);
                    }
                }
                return;
            }
            _ => {}
        }
        if cross && !triangle {
            self.inv_cross(src);
        }
        if square {
            self.inv_square(src, false);
        }
        if triangle {
            match src {
                InvSrc::Stock(i) => self.inv_triangle_storage(i),
                InvSrc::Armor(i) => {
                    self.inv_take_off_armor_slot(i);
                    self.audio.play(12);
                }
                InvSrc::Offhand => {
                    let st = self.save.player.stock.offhand;
                    if !st.is_empty() {
                        let left = self.save.player.stock.add_stack(st);
                        if left.is_empty() {
                            self.save.player.stock.offhand = ItemStack::EMPTY;
                        }
                        self.save.player.hotbar_sync();
                        self.dirty = true;
                        self.audio.play(12);
                    }
                }
                _ => {}
            }
        }
        self.save.player.hotbar_sync();
    }

    /// Old recipe-book controls, now only active on the dedicated recipe page.
    fn key_recipe_book(&mut self, sc: i32, shift: bool) {
        let cols = self.visible_recipes();
        let n = cols.len();
        match sc {
            SC_ESCAPE | SC_E | SC_Q => {
                self.inv_return_carry();
                self.audio.play(self.audio.click());
                self.screen = Screen::World;
            }
            SC_W | SC_UP => {
                if n > 0 {
                    self.craft.sel = (self.craft.sel + n - 1) % n;
                }
                self.audio.play(self.audio.click());
            }
            SC_S | SC_DOWN => {
                if n > 0 {
                    self.craft.sel = (self.craft.sel + 1) % n;
                }
                self.audio.play(self.audio.click());
            }
            SC_LEFT | SC_A => {
                self.craft.tab = (self.craft.tab + 3) % 4;
                self.craft.sel = 0;
                self.craft.scroll = 0;
                self.audio.play(self.audio.click());
            }
            SC_RIGHT | SC_D => {
                self.craft.tab = (self.craft.tab + 1) % 4;
                self.craft.sel = 0;
                self.craft.scroll = 0;
                self.audio.play(self.audio.click());
            }
            SC_C => {
                self.craft.hide = !self.craft.hide;
                self.craft.sel = 0;
                self.craft.scroll = 0;
                self.audio.play(self.audio.click());
            }
            SC_RETURN | SC_SPACE => {
                if let Some(ri) = self.selected_recipe() {
                    let mut times = 0;
                    loop {
                        if !self.craft_one(ri) {
                            break;
                        }
                        times += 1;
                        if !shift {
                            break;
                        }
                        if times > 64 {
                            break;
                        }
                    }
                    if times > 0 {
                        self.dirty = true;
                        self.audio.play(self.audio.confirm());
                        self.toast = format!("CRAFTED {}", recipes::recipe(ri).label);
                        self.toast_t = 100;
                    }
                }
            }
            SC_G => {
                if self.equip_best_armor() {
                    self.dirty = true;
                    self.audio.play(self.audio.confirm());
                    self.toast = "ARMOR EQUIPPED".into();
                } else {
                    self.audio.play(self.audio.click());
                    self.toast = "NOTHING TO WEAR".into();
                }
                self.toast_t = 100;
            }
            SC_U => {
                if self.take_off_armor() {
                    self.dirty = true;
                    self.audio.play(self.audio.confirm());
                    self.toast = "ARMOR REMOVED".into();
                }
                self.toast_t = 100;
            }
            SC_H => {
                self.swap_offhand();
                self.dirty = true;
                self.audio.play(self.audio.click());
            }
            SC_V => {
                self.cycle_weapon();
                self.dirty = true;
                self.audio.play(self.audio.click());
            }
            SC_R => {
                self.inv_sort_hotbar();
            }
            _ => {}
        }
        self.clamp_craft_sel();
    }

    fn key_chest(&mut self, sc: i32) {
        let idx = match self.screen {
            Screen::Chest(i) => i,
            _ => return,
        };
        self.inv.open_idx = idx;
        if sc == SC_ESCAPE {
            self.inv_return_carry();
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
            return;
        }
        if sc == SC_Q {
            if !self.inv.carry.is_empty() {
                self.inv_drop_carry();
                return;
            }
            self.inv_return_carry();
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
            return;
        }
        if sc == SC_R {
            self.inv_sort_hotbar();
            return;
        }
        if self.inv_move_ui(sc, false, true, false) {
            return;
        }
        let Some(src) = Self::inv_chest_loc(self.inv.cur_x, self.inv.cur_y) else {
            return;
        };
        let cross = sc == SC_RETURN || sc == SC_SPACE;
        let shift = sc == SC_RETURN || sc == SC_SPACE || sc == SC_T;
        let _ = shift;
        let shift_held = self.key_held(sdl::SC_LSHIFT) || self.key_held(sdl::SC_RSHIFT);
        let triangle = sc == SC_T || (cross && shift_held);
        if triangle {
            match src {
                InvSrc::Chest(s) => {
                    let st = self.inv_get_src(InvSrc::Chest(s));
                    if !st.is_empty() {
                        self.inv_set_src(InvSrc::Chest(s), ItemStack::EMPTY);
                        let left = self.save.player.stock.add_stack(st);
                        if !left.is_empty() {
                            let _ = self.inv_set_src(InvSrc::Chest(s), left);
                        }
                        self.save.player.hotbar_sync();
                        self.dirty = true;
                        self.audio.play(12);
                    }
                }
                InvSrc::Stock(i) => {
                    let st = self.save.player.stock.slots[i];
                    if !st.is_empty() {
                        self.save.player.stock.slots[i] = ItemStack::EMPTY;
                        let left = if let Some(c) = self.save.chests.get_mut(idx) {
                            inventory::add_stack_to_slots(&mut c.slots, st)
                        } else {
                            st
                        };
                        if !left.is_empty() {
                            self.save.player.stock.slots[i] = left;
                        }
                        self.save.player.hotbar_sync();
                        self.dirty = true;
                        self.audio.play(12);
                    }
                }
                _ => {}
            }
            return;
        }
        if cross {
            self.inv_cross(src);
        }
        if sc == SC_X {
            self.inv_square(src, false);
        }
    }

    fn key_furnace(&mut self, sc: i32) {
        let idx = match self.screen {
            Screen::Furnace(i) => i,
            _ => return,
        };
        self.inv.open_idx = idx;
        if sc == SC_ESCAPE {
            self.inv_return_carry();
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
            return;
        }
        if sc == SC_Q {
            if !self.inv.carry.is_empty() {
                self.inv_drop_carry();
                return;
            }
            self.inv_return_carry();
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
            return;
        }
        if self.inv_move_ui(sc, false, false, true) {
            return;
        }
        let Some(src) = Self::inv_furn_loc(self.inv.cur_x, self.inv.cur_y) else {
            return;
        };
        match src {
            InvSrc::FurnFuel => {
                if sc == SC_RETURN || sc == SC_SPACE {
                    self.inv_deposit_fuel(false);
                } else if sc == SC_X {
                    self.inv_deposit_fuel(true);
                }
            }
            InvSrc::FurnOut => {
                if sc == SC_RETURN || sc == SC_SPACE {
                    if self.inv.carry.is_empty() {
                        let st = self.inv_get_src(InvSrc::FurnOut);
                        if !st.is_empty() {
                            let out = st.item;
                            let n = st.count as u16;
                            let left = self.save.player.inv_give_stack(
                                ItemStack::new(out, st.count),
                            );
                            if left.is_empty() {
                                self.inv_set_src(InvSrc::FurnOut, ItemStack::EMPTY);
                                let xp100 = match out {
                                    crate::IRON_INGOT => 70,
                                    crate::COOKED_MEAT => 35,
                                    crate::BRICK => 30,
                                    crate::GLASS | crate::STONE => 10,
                                    _ => 0,
                                };
                                self.save.player.xp += n as i32 * xp100 / 100;
                                self.toast = format!("TOOK {} {}", n, blocks::block_name(out));
                                self.toast_t = 90;
                                self.dirty = true;
                                self.audio.play(self.audio.confirm());
                            } else {
                                let _ = self.inv_set_src(InvSrc::FurnOut, left);
                                self.audio.play(12);
                            }
                        }
                    } else {
                        self.audio.play(12);
                    }
                } else if sc == SC_T || (sc == SC_RETURN && self.key_held(sdl::SC_LSHIFT)) {
                    // Quick-take output into the pack, dropping overflow.
                    let st = self.inv_get_src(InvSrc::FurnOut);
                    if !st.is_empty() {
                        self.inv_set_src(InvSrc::FurnOut, ItemStack::EMPTY);
                        self.give_stack(ItemStack::new(st.item, st.count));
                        let xp100 = match st.item {
                            crate::IRON_INGOT => 70,
                            crate::COOKED_MEAT => 35,
                            crate::BRICK => 30,
                            crate::GLASS | crate::STONE => 10,
                            _ => 0,
                        };
                        self.save.player.xp += st.count as i32 * xp100 / 100;
                        self.toast = format!("TOOK {} {}", st.count, blocks::block_name(st.item));
                        self.toast_t = 90;
                        self.dirty = true;
                        self.audio.play(self.audio.confirm());
                    }
                }
            }
            _ => {
                if sc == SC_RETURN || sc == SC_SPACE {
                    self.inv_cross(src);
                }
                if sc == SC_X {
                    self.inv_square(src, false);
                }
                if sc == SC_T {
                    match src {
                        InvSrc::Stock(i) => self.inv_triangle_storage(i),
                        InvSrc::FurnIn => {
                            let st = self.inv_get_src(InvSrc::FurnIn);
                            if !st.is_empty() {
                                self.inv_set_src(InvSrc::FurnIn, ItemStack::EMPTY);
                                let left = self.save.player.stock.add_stack(st);
                                if !left.is_empty() {
                                    let _ = self.inv_set_src(InvSrc::FurnIn, left);
                                }
                                self.save.player.hotbar_sync();
                                self.dirty = true;
                                self.audio.play(12);
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn key_sign(&mut self, sc: i32, slot: u8) {
        match sc {
            SC_RETURN | SC_SPACE => {
                let text = &self.sign_buf[..self.sign_len];
                self.save.signs.set(slot, text);
                self.audio.play(self.audio.confirm());
                self.screen = Screen::World;
            }
            SC_ESCAPE => {
                // Leaving the keyboard blank drops the sign's text (PS Circle).
                self.audio.play(self.audio.click());
                self.screen = Screen::World;
            }
            SC_BACKSPACE => {
                if self.sign_len > 0 {
                    self.sign_len -= 1;
                    let idx = self.sign_len;
                    self.sign_buf[idx] = b' ';
                    self.sign_row = idx / 16;
                    self.sign_col = idx % 16;
                }
            }
            SC_TAB => {
                // Tab inserts a newline by filling the rest of the line.
                if self.sign_len < 64 {
                    let next_line = ((self.sign_len / 16) + 1).min(3) * 16;
                    while self.sign_len <= next_line && self.sign_len < 64 {
                        self.sign_buf[self.sign_len] = b' ';
                        self.sign_len += 1;
                    }
                    self.sign_row = (self.sign_len / 16).min(3);
                    self.sign_col = 0;
                }
            }
            _ => {}
        }
    }

    // --------------------------------------------------------------------
    // Settings keys
    // --------------------------------------------------------------------
    const SETTINGS_ROWS: usize = 15;
    pub fn set_display_scale(&mut self, scale: u8) {
        self.display_scale = scale.min(16);
        self.settings.game_bytes[GB_DISPLAY_SCALE] = self.display_scale;
    }
    pub fn set_display_fullscreen(&mut self, on: bool) {
        self.display_fullscreen = on;
        self.settings.game_bytes[GB_FULLSCREEN] = on as u8;
    }
    /// CLI-only overrides (recorded in the in-memory profile too).
    pub fn apply_cli_display(&mut self, scale: Option<u8>, fullscreen: Option<bool>) {
        if let Some(s) = scale {
            self.set_display_scale(s);
        }
        if let Some(f) = fullscreen {
            self.set_display_fullscreen(f);
        }
    }
    fn settings_page_rows(page: u8) -> &'static [(&'static str, Option<usize>)] {
        match page {
            1 => &[
                ("BRIGHTNESS", Some(0)),
                ("UI SAFE AREA", Some(1)),
                ("WINDOW SCALE", Some(11)),
                ("FULLSCREEN", Some(12)),
                ("VIEW BOBBING", Some(6)),
                ("DONE", None),
            ],
            2 => &[
                ("MUSIC VOLUME", Some(2)),
                ("SFX VOLUME", Some(3)),
                ("DONE", None),
            ],
            3 => &[
                ("LOOK SPEED X", Some(4)),
                ("INVERT LOOK Y", Some(5)),
                ("LOOK SPEED Y", Some(7)),
                ("LOOK DEADZONE", Some(15)),
                ("MOVE DEADZONE", Some(16)),
                ("DONE", None),
            ],
            4 => &[
                ("TOGGLE SPRINT", Some(8)),
                ("TOGGLE SNEAK", Some(9)),
                ("30 FPS CAP", Some(10)),
                ("DONE", None),
            ],
            _ => &[
                ("VIDEO SETTINGS...", Some(100)),
                ("MUSIC & SOUNDS...", Some(101)),
                ("STICK SETTINGS...", Some(102)),
                ("GAMEPLAY...", Some(103)),
                ("SAVE SETTINGS", Some(104)),
                ("DONE", Some(105)),
            ],
        }
    }

    fn key_settings(&mut self, sc: i32, from_title: bool) {
        let rows = Self::settings_page_rows(self.settings_page);
        let n = rows.len();
        if n == 0 {
            return;
        }
        if self.settings_sel >= n {
            self.settings_sel = n - 1;
        }
        if sc == SC_UP || sc == SC_W {
            self.settings_sel = (self.settings_sel + n - 1) % n;
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            self.settings_sel = (self.settings_sel + 1) % n;
            self.audio.play(self.audio.click());
        } else if matches!(sc, SC_LEFT | SC_A | SC_RIGHT | SC_D) {
            let dir: i8 = if sc == SC_LEFT || sc == SC_A { -1 } else { 1 };
            if let Some(idx) = rows[self.settings_sel].1 {
                if idx < 100 {
                    self.adjust_setting(idx, dir);
                    self.audio.play(self.audio.click());
                }
            }
        } else if sc == SC_RETURN || sc == SC_SPACE {
            match rows[self.settings_sel].1 {
                Some(100) => {
                    self.settings_page = 1;
                    self.settings_sel = 0;
                    self.audio.play(self.audio.confirm());
                }
                Some(101) => {
                    self.settings_page = 2;
                    self.settings_sel = 0;
                    self.audio.play(self.audio.confirm());
                }
                Some(102) => {
                    self.settings_page = 3;
                    self.settings_sel = 0;
                    self.audio.play(self.audio.confirm());
                }
                Some(103) => {
                    self.settings_page = 4;
                    self.settings_sel = 0;
                    self.audio.play(self.audio.confirm());
                }
                Some(104) => {
                    self.save_settings(false);
                    self.audio.play(self.audio.confirm());
                }
                Some(105) => {
                    self.audio.play(self.audio.click());
                    self.screen = if from_title {
                        Screen::Title
                    } else {
                        Screen::Pause
                    };
                }
                Some(idx) => {
                    self.adjust_setting(idx, 1);
                    self.audio.play(self.audio.click());
                }
                None => {
                    if self.settings_page == 0 {
                        self.audio.play(self.audio.click());
                        self.screen = if from_title {
                            Screen::Title
                        } else {
                            Screen::Pause
                        };
                    } else {
                        self.settings_page = 0;
                        self.settings_sel = 0;
                        self.audio.play(self.audio.click());
                    }
                }
            }
        } else if sc == SC_ESCAPE {
            self.audio.play(self.audio.click());
            if self.settings_page != 0 {
                self.settings_page = 0;
                self.settings_sel = 0;
            } else {
                self.screen = if from_title {
                    Screen::Title
                } else {
                    Screen::Pause
                };
            }
        }
    }

    fn adjust_setting(&mut self, row: usize, dir: i8) {
        match row {
            0 => {
                self.settings.brightness = self.settings.brightness.stepped(dir);
            }
            1 => {
                let v = self.ui_scale_level as i8 + dir;
                let v = v.clamp(0, 3) as u8;
                self.ui_scale_level = v;
                self.settings.game_bytes[0] = v;
            }
            2 => {
                let v = self.settings.music_volume as i16 + dir as i16 * 5;
                self.settings.music_volume = v.clamp(0, 100) as u8;
                self.music.set_volume(
                    &mut self.audio,
                    self.settings.music_volume as i32,
                    self.music_clock,
                );
            }
            3 => {
                let v = self.settings.sfx_volume as i16 + dir as i16 * 5;
                self.settings.sfx_volume = v.clamp(0, 100) as u8;
                self.audio.mixer.set_volume(self.settings.sfx_volume as i32);
            }
            4 => {
                let v = self.settings.look_speed_percent as i16 + dir as i16 * 5;
                self.settings.look_speed_percent = v.clamp(25, 200) as u8;
            }
            5 => {
                self.settings.set_invert_y(!self.settings.invert_y());
            }
            6 => {
                let on = self.settings.game_flags() & (1 << 3) != 0;
                self.settings.set_game_flag(1 << 3, !on);
            }
            7 => {
                let cur = if self.settings.game_bytes[1] == 0 {
                    100
                } else {
                    self.settings.game_bytes[1] as i16
                };
                let v = (cur + dir as i16 * 5).clamp(25, 200) as u8;
                self.settings.game_bytes[1] = v;
            }
            8 => {
                let on = self.settings.game_flags() & (1 << 5) != 0;
                self.settings.set_game_flag(1 << 5, !on);
            }
            9 => {
                let on = self.settings.game_flags() & (1 << 6) != 0;
                self.settings.set_game_flag(1 << 6, !on);
            }
            10 => {
                self.settings.game_bytes[2] = if self.settings.game_bytes[2] == 1 { 0 } else { 1 };
            }
            11 => {
                let n = if dir > 0 {
                    if self.display_scale == 0 {
                        1
                    } else if self.display_scale >= 16 {
                        0
                    } else {
                        self.display_scale + 1
                    }
                } else if self.display_scale == 0 {
                    16
                } else {
                    self.display_scale - 1
                };
                self.set_display_scale(n);
            }
            12 => {
                self.set_display_fullscreen(!self.display_fullscreen);
            }
            15 => {
                let v = self.settings.look_deadzone as i16 + dir as i16 * 5;
                self.settings.look_deadzone = v.clamp(0, 127) as u8;
            }
            16 => {
                let v = self.settings.move_deadzone as i16 + dir as i16 * 5;
                self.settings.move_deadzone = v.clamp(0, 127) as u8;
            }
            _ => {}
        }
    }

    fn save_settings(&mut self, confirm: bool) {
        // First probe formatting state like the PS1 two-stage prompt.
        let formatted = match self.card.is_formatted() {
            Ok(f) => f,
            Err(_) => {
                self.settings_msg = "NO MEMORY CARD IN SLOT 1".into();
                return;
            }
        };
        if !formatted && !confirm {
            self.settings_format_ok = true;
            self.settings_msg = "BLANK CARD: SAVE AGAIN TO FORMAT".into();
            return;
        }
        if formatted && confirm {
            self.settings_format_ok = false;
            self.settings_msg = "CARD CHANGED - NOT SAVED".into();
            return;
        }
        if !formatted && confirm {
            if self.card.format().is_err() {
                self.settings_msg = "FAILED".into();
                self.settings_format_ok = false;
                return;
            }
        }
        let res = psx_settings::save(
            &mut self.card.card(),
            save::SETTINGS_FILE,
            save::SETTINGS_TITLE,
            &self.settings,
        );
        match res {
            Ok(()) => {
                let icon = crate::card_icon::grass_block();
                let mut c = self.card.card();
                if crate::card_icon::patch_icon(&mut c, save::SETTINGS_FILE.as_bytes(), &icon)
                    .is_err()
                {
                    self.settings_msg = "FAILED".into();
                    return;
                }
                let _ = self.card.save();
                self.settings_format_ok = false;
                self.settings_msg = "SAVED".into();
            }
            Err(_) => {
                self.settings_msg = "FAILED".into();
            }
        }
    }

    // --------------------------------------------------------------------
    // World lifecycle & saving
    // --------------------------------------------------------------------
    pub fn start_new_world(&mut self) {
        self.demo.reset_session();
        let seed_extra: i32 = self.new_world.seed_text.trim().parse().unwrap_or(0);
        mode::reset();
        mode::set_creative(self.new_world.creative);
        mode::set_flat(self.new_world.flat);
        mode::set_sky(self.new_world.sky);
        mode::set_peaceful(self.new_world.peaceful);
        self.world.clear(seed_extra, 0);
        let (bx, bz) = crate::terrain::pick_spawn(seed_extra, 8, 8);
        let empty_edits = Edits::new();
        self.world.ensure_ring_order(bx, bz, &empty_edits, 2);
        // Spawn search, same as PS spawn_player.
        let (mut sx, mut sz) = if mode::flat() {
            (bx, bz)
        } else {
            let mut found = (bx, bz);
            'search: for r in 0..=22i32 {
                for dz in -r..=r {
                    for dx in -r..=r {
                        if dx.abs().max(dz.abs()) == r {
                            let x = bx + dx;
                            let z = bz + dz;
                            if self.world.column_loaded(x, z) {
                                let h = self.world.surface_y(0, x, z);
                                let top = self.world.get(0, x, h - 1, z);
                                let ground_ok = matches!(
                                    top,
                                    crate::GRASS
                                        | crate::DIRT
                                        | crate::SAND
                                        | crate::SNOW
                                        | crate::STONE
                                );
                                let room_ok = self.world.get(0, x, h, z) == AIR
                                    && self.world.get(0, x, h + 1, z) == AIR;
                                if (30..=40).contains(&h) && ground_ok && room_ok {
                                    found = (x, z);
                                    break 'search;
                                }
                            }
                        }
                    }
                }
            }
            found
        };
        if mode::flat() {
            sx = bx;
            sz = bz;
        }
        let edits = Edits::new();
        self.world.ensure_chunk(crate::floor_div(sx, 16), crate::floor_div(sz, 16), &edits);
        let h = self.world.surface_y(0, sx, sz);
        let mut p = Player::new_at(sx * BLOCK + BLOCK / 2, h * BLOCK, sz * BLOCK + BLOCK / 2);
        p.give_starter_kit();
        self.save = WorldSave::new(p, seed_extra, sx, sz);
        if !self.new_world.name_text.is_empty() {
            let mut n = [b' '; save::NAME_BYTES];
            for (i, b) in self.new_world.name_text.as_bytes().iter().take(8).enumerate() {
                n[i] = *b;
            }
            self.save.name = save::clean_name(n);
        }
        self.save.flags = mode::flags();
        self.save.edits = edits;
        self.save.signs = Signs::new();
        self.has_world = true;
        self.cur_slot = None;
        self.owned = false;
        self.save_format_ok = false;
        self.load_error = None;
        self.dirty = false;
        self.load_armed = false;
        self.last_death = None;
        self.sprint_latched = false;
        self.sneak_latched = false;
        self.hud_hidden = false;
        self.screen = Screen::World;
        self.inv.page = 0;
        self.inv.cat_page = 0;
        self.inv.reset_cursor();
        self.inv.clear_carry();
        self.save.player.hotbar_sync();
        self.reset_runtime_pos();
        self.reset_world_systems(true);
        self.music.enter_world(&mut self.audio, self.music_clock);
        self.toast = "NEW WORLD".into();
        self.toast_t = 120;
        self.audio.play(self.audio.confirm());
    }

    fn unstuck_player(&mut self) {
        let mut guard = 0;
        while self
            .world
            .aabb_collides(self.save.player.x, self.save.player.y, self.save.player.z)
            && self.save.player.y < crate::world::CH * BLOCK
            && guard < crate::world::CH
        {
            self.save.player.y += BLOCK;
            guard += 1;
        }
        if guard > 0 {
            self.save.player.vy = 0;
            self.save.player.fall_peak = self.save.player.y;
        }
    }

    fn open_load_list(&mut self, from_title: bool) {
        self.load_from_title = from_title;
        self.load_entries = save::worlds(&mut self.card);
        self.load_sel = self
            .cur_slot
            .and_then(|slot| self.load_entries.iter().position(|e| e.slot == slot))
            .map(|i| i + 1)
            .unwrap_or(0);
        self.load_error = None;
        self.load_armed = false;
        self.load_delete_armed = false;
        self.screen = Screen::LoadList { from_title };
    }

    fn reset_runtime_pos(&mut self) {
        self.riding = -1;
        let p = &self.save.player;
        self.xf = p.x as f32;
        self.yf = p.y as f32;
        self.zf = p.z as f32;
        self.vy = 0.0;
        self.on_ground = false;
        self.jump_was_down = false;
        self.mine_progress = 0;
        self.mine_target = (i32::MIN, i32::MIN, i32::MIN);
    }

    /// Refresh all saved fields from live runtime state (same sync a save or
    /// demo snapshot performs).
    pub fn prepare_save_state(&mut self) {
        self.save.dim = self.world.dim;
        self.save.seed = self.world.seed;
        self.save.flags = mode::flags();
        self.save.day = self.save.day % DAY_LEN;
        self.save.dragon_slain = crate::mob::dragon_slain();
        let (wflags, r_t, t_t, c_t) = self.sim.weather_saved();
        self.save.weather_flags = wflags;
        self.save.rain_t = r_t;
        self.save.thunder_t = t_t;
        self.save.clear_t = c_t;
        let mut parked = [crate::mob::NO_PARKED; crate::TAMED_CAP];
        let n = {
            let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
            crate::mob::tamed_list(&mut parked)
        };
        self.save.n_wolves = n.min(crate::TAMED_CAP);
        for i in 0..crate::TAMED_CAP {
            self.save.wolves[i] = if i < self.save.n_wolves {
                save::Wolf {
                    dim: parked[i].dim,
                    hp: parked[i].hp,
                    x: parked[i].x,
                    y: parked[i].y,
                    z: parked[i].z,
                    sit: parked[i].sit,
                }
            } else {
                save::NO_WOLF
            };
        }
        self.save.player.fall_peak = self.save.player.y;
        self.save.player.hotbar_sync();
    }

    pub fn save_current(&mut self, confirm: bool) -> bool {
        if !self.has_world {
            return false;
        }
        let target = match self.cur_slot {
            Some(s) => s,
            None => {
                let existing: Vec<u8> = self
                    .card
                    .list()
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|e| save::world_slot_of(e.name()))
                    .collect();
                match (0u8..99).find(|s| !existing.contains(s)) {
                    Some(s) => s,
                    None => {
                        self.save_msg = "MEMORY CARD FULL".into();
                        return false;
                    }
                }
            }
        };
        self.prepare_save_state();
        let outcome = save::save_world(&mut self.card, &mut self.save, Some(target), confirm);
        match outcome {
            Outcome::Saved => {
                self.cur_slot = Some(target);
                self.owned = true;
                self.save_format_ok = false;
                self.save_msg = "SAVED".into();
                self.dirty = false;
                self.load_armed = false;
                self.toast("SAVED");
                true
            }
            Outcome::NeedFormat => {
                self.save_format_ok = true;
                self.save_msg = "BLANK CARD: SAVE AGAIN TO FORMAT".into();
                self.toast("BLANK CARD: PRESS SAVE AGAIN");
                false
            }
            Outcome::CardChanged => {
                self.save_format_ok = false;
                self.save_msg = "CARD CHANGED - NOT SAVED".into();
                false
            }
            Outcome::NoCard => {
                self.save_msg = "NO MEMORY CARD IN SLOT 1".into();
                false
            }
            Outcome::Full => {
                self.save_msg = "MEMORY CARD FULL".into();
                false
            }
            Outcome::Failed => {
                self.save_msg = "SAVE FAILED - CHECK THE CARD".into();
                false
            }
        }
    }

    pub fn load_slot(&mut self, slot: u8) -> Result<(), &'static str> {
        let ws = save::load_world(&mut self.card, slot)?;
        self.demo.reset_session();
        mode::apply_flags(ws.flags);
        let (px, py, pz) = (ws.player.x, ws.player.y, ws.player.z);
        self.save = ws;
        self.world.clear(self.save.seed, self.save.dim);
        let bx = crate::world_to_block_x(px);
        let bz = crate::world_to_block_z(pz);
        self.world.ensure_ring_order(bx, bz, &self.save.edits, 2);
        // Loaded world's spawn/respawn columns follow the saved data.
        self.has_world = true;
        self.cur_slot = Some(slot);
        self.owned = true;
        self.save_format_ok = false;
        self.unstuck_player();
        self.screen = Screen::World;
        self.inv.page = 0;
        self.inv.cat_page = 0;
        self.inv.reset_cursor();
        self.inv.clear_carry();
        self.save.player.hotbar_sync();
        self.reset_runtime_pos();
        self.save.player.pitch = self.save.player.pitch.clamp(-1024, 1024);
        self.reset_world_systems(false);
        self.dirty = false;
        self.load_armed = false;
        self.last_death = None;
        self.sprint_latched = false;
        self.sneak_latched = false;
        self.hud_hidden = false;
        let _ = crate::shim::take_dirty();
        self.music.enter_world(&mut self.audio, self.music_clock);
        self.toast = "LOADED".into();
        self.toast_t = 120;
        self.audio.play(self.audio.confirm());
        let _ = (py, bx, bz);
        Ok(())
    }

    // --------------------------------------------------------------------
    // Gameplay input helpers
    // --------------------------------------------------------------------
    fn open_inventory(&mut self, at_bench: bool) {
        self.craft.at_bench = at_bench || self.near_crafting_table();
        self.craft.sel = 0;
        self.craft.scroll = 0;
        self.inv.page = 0;
        self.inv.cat_page = 0;
        self.inv.reset_cursor();
        self.inv.clear_carry();
        self.screen = Screen::Inventory;
        self.audio.play(self.audio.click());
    }

    /// Plan a new door beside an existing same-wall door as a double-door
    /// leaf: returns `facing | (hinge << 2)`. Pure; mirror the partner after
    /// placing the new door.
    fn double_door_plan_at(
        &self,
        dim: u8,
        px: i32,
        py: i32,
        pz: i32,
        facing: u8,
    ) -> u8 {
        let f = facing & 3;
        let sx = bstate::FDZ[f as usize];
        let sz = -bstate::FDX[f as usize];
        for side in [-1i32, 1] {
            let nx = px + sx * side;
            let nz = pz + sz * side;
            let n = self.world.get(dim, nx, py, nz);
            if bstate::is_door(n) {
                let g = bstate::door_facing(n);
                if g == f || g == ((f + 2) & 3) {
                    let ex = bstate::FDZ[g as usize];
                    let ez = -bstate::FDX[g as usize];
                    let dot = (px - nx) * ex + (pz - nz) * ez;
                    return g | if dot > 0 { 0 } else { 4 };
                }
            }
        }
        f
    }

    fn mirror_double_door_partner(
        &mut self,
        dim: u8,
        px: i32,
        py: i32,
        pz: i32,
        facing: u8,
        hinge: bool,
    ) {
        let f = facing & 3;
        let ex = bstate::FDZ[f as usize];
        let ez = -bstate::FDX[f as usize];
        let (nx, nz) = if hinge {
            (px + ex, pz + ez)
        } else {
            (px - ex, pz - ez)
        };
        let n = self.world.get(dim, nx, py, nz);
        let want_hinge = !hinge;
        if bstate::is_door(n)
            && (bstate::door_facing(n) != f || bstate::door_hinge(n) != want_hinge)
        {
            let open = bstate::door_open(n);
            let low = if bstate::door_upper(n) { py - 1 } else { py };
            for half in 0..2 {
                let cy = low + half;
                let c = self.world.get(dim, nx, cy, nz);
                if bstate::is_door(c) {
                    let _ = self.record_set(
                        nx,
                        cy,
                        nz,
                        bstate::door_hinged(half == 1, f, open, want_hinge),
                    );
                }
            }
        }
    }

    fn near_crafting_table(&self) -> bool {
        let p = &self.save.player;
        let bx = crate::world_to_block_x(p.x);
        let by = crate::world_to_block_y(p.y + 32);
        let bz = crate::world_to_block_z(p.z);
        for dy in -2..=2 {
            for dz in -4..=4 {
                for dx in -4..=4 {
                    if kind_of(self.world.get(self.world.dim, bx + dx, by + dy, bz + dz))
                        == CRAFT_TABLE
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn visible_recipes(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for i in 0..recipes::recipe_count() {
            if recipes::recipe_tab(i) != self.craft.tab {
                continue;
            }
            if !self.craft.at_bench && recipes::needs_bench(i) {
                continue;
            }
            if self.craft.hide && !recipes::can_craft(i, &self.save.player) {
                continue;
            }
            out.push(i);
        }
        out
    }

    fn clamp_craft_sel(&mut self) {
        let n = self.visible_recipes().len();
        if n == 0 {
            self.craft.sel = 0;
            self.craft.scroll = 0;
        } else if self.craft.sel >= n {
            self.craft.sel = n - 1;
        }
        let vis = 12usize;
        if self.craft.sel < self.craft.scroll {
            self.craft.scroll = self.craft.sel;
        } else if self.craft.sel >= self.craft.scroll + vis {
            self.craft.scroll = self.craft.sel - vis + 1;
        }
    }

    fn selected_recipe(&self) -> Option<usize> {
        self.visible_recipes().get(self.craft.sel).copied()
    }

    fn craft_one(&mut self, ri: usize) -> bool {
        if !recipes::can_craft(ri, &self.save.player) {
            return false;
        }
        let r = recipes::recipe(ri);
        for k in 0..r.n_in as usize {
            self.save.player.stock.remove_item(r.in_item[k], r.in_qty[k]);
        }
        if recipes::is_tool_recipe(r.out) {
            let class = match r.out {
                crate::CRAFT_AXE => crate::TOOL_AXE,
                crate::CRAFT_SHOVEL => crate::TOOL_SHOVEL,
                crate::CRAFT_SWORD => crate::TOOL_SWORD,
                _ => TOOL_PICK,
            };
            let item = inventory::tool_item(class, r.out_qty as u8);
            self.give_item(item, 1);
            self.toast = match r.out {
                crate::CRAFT_AXE => "AXE CRAFTED".into(),
                crate::CRAFT_SHOVEL => "SHOVEL CRAFTED".into(),
                crate::CRAFT_SWORD => "SWORD CRAFTED".into(),
                _ => "PICKAXE CRAFTED".into(),
            };
            self.toast_t = 100;
        } else if (crate::CRAFT_HELMET..=crate::CRAFT_BOOTS).contains(&r.out) {
            let slot = (r.out - crate::CRAFT_HELMET) as usize;
            let tier = r.out_qty as usize - 1;
            self.give_item(crate::armor_item(tier, slot), 1);
        } else {
            self.give_item(r.out, r.out_qty);
        }
        self.save.player.hotbar_sync();
        true
    }

    fn drop_selected(&mut self) {
        if mode::creative() {
            return;
        }
        let item = self.save.player.held_item();
        if item == AIR {
            return;
        }
        let st = self.save.player.held_stack();
        if st.is_empty() {
            return;
        }
        // Take one item off the held stack preserving durability.
        let mut one = st;
        let rest = one.split(1);
        *self.save.player.stock.selected_stack_mut() = one;
        self.save.player.hotbar_sync();
        let (fx, fy, fz) = self.camera_forward_q12();
        let p = &self.save.player;
        let seed = item as u32 ^ 1u32.rotate_left(8);
        if self.sim.drops.len() < 64 {
            self.sim.spawn_stack_drop(
                p.x + fx / 2,
                p.y + EYE_HEIGHT,
                p.z + fz / 2,
                rest,
                self.game_tick as u32 ^ seed,
            );
        } else {
            // Drop pool full: put it back.
            let left = self.save.player.stock.add_stack(rest);
            let _ = left;
        }
        let _ = (fy,);
        self.toast = format!("DROPPED {}", blocks::block_name(item));
        self.toast_t = 70;
        self.dirty = true;
    }

    fn drop_selected_stack(&mut self) {
        if mode::creative() {
            return;
        }
        let st = self.save.player.held_stack();
        if st.is_empty() {
            return;
        }
        *self.save.player.stock.selected_stack_mut() = ItemStack::EMPTY;
        self.save.player.hotbar_sync();
        let (fx, fy, fz) = self.camera_forward_q12();
        let p = &self.save.player;
        let wx = p.x + fx / 2;
        let wy = p.y + EYE_HEIGHT;
        let wz = p.z + fz / 2;
        if self.sim.drops.len() < 64 {
            self.sim.spawn_stack_drop(
                wx,
                wy,
                wz,
                st,
                self.game_tick as u32,
            );
        } else {
            let _ = self.save.player.stock.add_stack(st);
            self.save.player.hotbar_sync();
            return;
        }
        let _ = (fy,);
        self.toast = format!("DROPPED {} x{}", blocks::block_name(st.item), st.count);
        self.toast_t = 70;
        self.dirty = true;
    }

    fn sort_hotbar(&mut self) {
        self.inv_sort_hotbar();
    }

    fn pick_block(&mut self) {
        if !self.pick.hit {
            return;
        }
        let block = self
            .world
            .get(self.world.dim, self.pick.bx, self.pick.by, self.pick.bz);
        if block == AIR {
            return;
        }
        let item = match kind_of(block) {
            crate::WHEAT | crate::WHEAT_RIPE | crate::TALL_GRASS => crate::SEEDS,
            crate::PISTON_HEAD => crate::PISTON,
            k => k,
        };
        if item == AIR || !blocks::holdable(item) {
            return;
        }
        if mode::creative() {
            let mut has = false;
            for s in self.save.player.stock.slots.iter() {
                if s.item == item && !s.is_empty() {
                    has = true;
                    break;
                }
            }
            if !has {
                let max = inventory::item_max_stack(item);
                if max > 0 {
                    let st = ItemStack::new(item, max);
                    let _ = self.save.player.stock.add_stack(st);
                }
            }
        } else if self.inv_count(item) == 0 {
            self.audio.play(self.audio.click());
            return;
        }
        // Select an existing hotbar stack of this item, or swap it into the
        // selected slot.
        let mut found = None;
        for j in 0..inventory::HOTBAR_SLOTS {
            if self.save.player.stock.slots[j].item == item
                && !self.save.player.stock.slots[j].is_empty()
            {
                found = Some(j);
                break;
            }
        }
        if let Some(j) = found {
            self.select_hotbar(j);
        } else {
            let sel = self.save.player.stock.selected as usize;
            let max = inventory::item_max_stack(item);
            if max > 0 {
                // Try to move one existing stack of the item into the hand.
                let mut src = None;
                for j in 0..inventory::INV_SLOTS {
                    if self.save.player.stock.slots[j].item == item
                        && !self.save.player.stock.slots[j].is_empty()
                    {
                        src = Some(j);
                        break;
                    }
                }
                if let Some(j) = src {
                    let st = self.save.player.stock.slots[j];
                    self.save.player.stock.slots[j] = self.save.player.stock.slots[sel];
                    self.save.player.stock.slots[sel] = st;
                }
            }
            self.save.player.hotbar_sync();
        }
        self.save.player.attack_t = 0;
        self.audio.play(self.audio.click());
    }

    // --------------------------------------------------------------------
    // Simulation tick
    // --------------------------------------------------------------------
    pub fn advance(&mut self, dt: f32) {
        // FPS counter.
        self.frame_count += 1;
        self.fps_t += dt;
        if self.fps_t >= 0.5 {
            self.fps = (self.frame_count as f32 / self.fps_t) as u32;
            self.frame_count = 0;
            self.fps_t = 0.0;
        }
        self.title_t = self.title_t.wrapping_add(1);
        if self.toast_t > 0 {
            self.toast_t -= 1;
            if self.toast_t == 0 {
                self.toast.clear();
            }
        }
        if self.title_notice_t > 0 {
            self.title_notice_t -= 1;
            if self.title_notice_t == 0 {
                self.title_notice.clear();
            }
        }
        self.demo.tick_notice();
        if self.hurt_flash > 0 {
            self.hurt_flash -= 1;
        }
        // Music runs on the sim clock and continues across menus/title.
        self.music_clock = self
            .music_clock
            .wrapping_add(((dt.min(0.1) * 60.0).round() as u64).max(1));
        let menu = !self.has_world
            || matches!(
                self.screen,
                Screen::Title
                    | Screen::LoadList { .. }
                    | Screen::NewWorld
                    | Screen::Settings { .. }
                    | Screen::Controls
                    | Screen::Credits
                    | Screen::DemoList { .. }
                    | Screen::DemoBlocks { .. }
                    | Screen::RecordChoice { .. }
            );
        if self.music.pick_due(self.music_clock) {
            self.music.start(&mut self.audio, self.music_clock, menu);
        }
        self.music.tick(&mut self.audio, self.music_clock);

        // Title-song-end attract: when the title piece finishes naturally
        // with no card open and no input held, load a random demo.
        if self.screen == Screen::Title && self.music.take_title_ended() {
            let idle = self.pad_buttons == 0
                && self.pad_move == [0.0, 0.0]
                && self.pad_look == [0.0, 0.0]
                && !self.mouse.iter().any(|&b| b)
                && self.keys.is_empty();
            if idle {
                let seed = self
                    .title_t
                    .wrapping_mul(2_654_435_761)
                    ^ self.music_clock as u32;
                if let Some(choice) = self.demo.pick_title_attract(seed, &mut self.card) {
                    self.demo_pending = Some((choice, false));
                    self.audio.play(self.audio.confirm());
                }
            }
        }
        if let Some((choice, attract)) = self.demo_pending.take() {
            if let Err(e) = self.start_demo(choice, attract) {
                self.demo.set_notice(e);
            }
        }

        // --- demo playback: one recorded frame per rendered call -------------
        if self.demo.playing() {
            if self.demo.take_cancel_requested() {
                self.leave_demo_to_title("");
                return;
            }
            if self.demo.playback_frame_no() > 0
                && self.demo.playback_frame_no() % 20 == 0
                && !crate::demo_run::DemoRun::disc_present()
            {
                self.leave_demo_to_title("DEMO STOPPED: INSERT GAME DISC");
                return;
            }
            let Some(frame) = self.demo.next_playback_frame() else {
                if self.demo_attract_loop {
                    self.chain_attract_demo();
                } else {
                    self.leave_demo_to_title("");
                }
                return;
            };
            let fno = self.demo.playback_frame_no().saturating_sub(1);
            let events = self.demo.audio_events_at(fno);
            for e in events {
                match e.cmd {
                    crate::demo_run::AUDIO_STOP => {
                        self.music.jukebox_stop(&mut self.audio, self.music_clock);
                    }
                    crate::demo_run::AUDIO_PLAY => {
                        self.music.jukebox_play(&mut self.audio, e.a, e.b);
                    }
                    _ => {}
                }
            }
            let was_world = self.screen == Screen::World;
            if was_world {
                self.demo_button_actions();
            }
            match self.screen {
                Screen::World => {
                    for _ in 0..frame.sim_n {
                        self.tick_world();
                        self.demo.end_tick();
                    }
                }
                Screen::Dead => {
                    if frame.pressed(button::CROSS) {
                        self.respawn();
                    }
                    self.demo.end_tick();
                }
                Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_) => {
                    if !was_world {
                        self.demo_menu_input();
                    }
                    for _ in 0..frame.sim_n {
                        self.tick_world();
                        self.demo.end_tick();
                    }
                }
                Screen::SignEdit { .. } => {
                    if frame.pressed(button::CIRCLE) || frame.pressed(button::START) {
                        self.on_key(SC_ESCAPE, false, false);
                    } else if frame.pressed(button::CROSS) {
                        self.on_key(SC_RETURN, false, false);
                    } else if !self.demo.modal_frames() {
                        self.on_key(SC_ESCAPE, false, false);
                    }
                    self.demo.end_tick();
                }
                _ => self.demo.end_tick(),
            }
            return;
        }

        // --- demo recording: sample once per rendered frame, fixed sim_n -----
        if self.demo.recording() {
            let gameplay_screen = matches!(
                self.screen,
                Screen::World | Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_)
            );
            if !gameplay_screen {
                self.accum = 0.0;
                return;
            }
            // Encode hotbar selections made with number keys/wheel as synthetic
            // L1/R1 frames (sim_n == 0) so playback selects the same slot.
            if self.screen == Screen::World {
                let mut guard = 0;
                while let Some(target) = self.demo_hotbar_target {
                    let cur = self.save.player.stock.selected as usize;
                    if target == cur || guard >= 8 {
                        self.demo_hotbar_target = None;
                        break;
                    }
                    let bit = if target > cur { button::R1 } else { button::L1 };
                    let st = crate::demo::FrameState::with_buttons(bit, 0);
                    if self.demo.input_near_full() || !self.demo.set_live_frame(st) {
                        self.demo_choice_sel = 0;
                        self.screen = Screen::RecordChoice { kind: 1 };
                        return;
                    }
                    let next = if bit == button::R1 {
                        (cur + 1) % inventory::HOTBAR_SLOTS
                    } else {
                        (cur + inventory::HOTBAR_SLOTS - 1) % inventory::HOTBAR_SLOTS
                    };
                    self.select_hotbar(next);
                    self.demo.end_tick();
                    guard += 1;
                }
            }
            self.accum += dt.min(0.1);
            let step = 1.0 / 60.0;
            let mut n = 0u32;
            while self.accum >= step && n < 6 {
                self.accum -= step;
                n += 1;
            }
            if n == 0 {
                return;
            }
            let st = self.build_record_frame(n);
            if self.demo.input_near_full() || !self.demo.set_live_frame(st) {
                self.demo_choice_sel = 0;
                self.screen = Screen::RecordChoice { kind: 1 };
                return;
            }
            for _ in 0..n {
                self.tick_world();
                self.demo.end_tick();
            }
            let (x, z, dim) = (
                self.save.player.x,
                self.save.player.z,
                self.world.dim,
            );
            self.demo.note_position(x, z, dim);
            return;
        }

        let gameplay_screen = matches!(
            self.screen,
            Screen::World | Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_)
        );
        if !gameplay_screen {
            self.accum = 0.0;
            return;
        }
        if self.screen == Screen::Jukebox {
            self.accum = 0.0;
            return;
        }
        self.accum += dt.min(0.1);
        let step = 1.0 / 60.0;
        let mut n = 0;
        while self.accum >= step && n < 6 {
            self.accum -= step;
            self.tick_world();
            n += 1;
        }
    }

    fn build_record_frame(&mut self, sim_n: u32) -> crate::demo::FrameState {
        use crate::sdl::*;
        let mut buttons = self.demo_pending_buttons;
        self.demo_pending_buttons = 0;
        let in_menu = matches!(self.screen, Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_));
        if !in_menu {
            if self.key_held(SC_SPACE) || self.pad_jump {
                buttons |= button::CROSS;
            }
            if self.key_held(sdl::SC_LSHIFT)
                || self.key_held(sdl::SC_RSHIFT)
                || self.pad_sneak
            {
                buttons |= button::CIRCLE;
            }
            if self.key_held(sdl::SC_LCTRL)
                || self.key_held(sdl::SC_RCTRL)
                || self.pad_sprint
            {
                buttons |= button::L3;
            }
            if self.mouse[1] || self.pad_attack {
                buttons |= button::R2;
            }
            if self.mouse[3] || self.pad_use {
                buttons |= button::L2;
            }
            if self.mouse[2] || self.pad_pick {
                buttons |= button::R3;
            }
        }
        if self.pad_buttons & (1 << PAD_BUTTON_LEFTSHOULDER) != 0 {
            buttons |= button::L1;
        }
        if self.pad_buttons & (1 << PAD_BUTTON_RIGHTSHOULDER) != 0 {
            buttons |= button::R1;
        }
        if self.pad_buttons & (1 << PAD_BUTTON_DPAD_UP) != 0 {
            buttons |= button::UP;
        }
        if self.pad_buttons & (1 << PAD_BUTTON_DPAD_DOWN) != 0 {
            buttons |= button::DOWN;
        }
        if self.pad_buttons & (1 << PAD_BUTTON_DPAD_LEFT) != 0 {
            buttons |= button::LEFT;
        }
        if self.pad_buttons & (1 << PAD_BUTTON_DPAD_RIGHT) != 0 {
            buttons |= button::RIGHT;
        }
        if self.pad_buttons & (1 << PAD_BUTTON_START) != 0 {
            buttons |= button::START;
        }
        let mut lx = 0i16;
        let mut ly = 0i16;
        let mut rx = 0i16;
        let mut ry = 0i16;
        if !in_menu {
            let fwd = (self.key_held(SC_W) as i32 - self.key_held(SC_S) as i32) as f32
                - self.pad_move[1];
            let strafe = (self.key_held(SC_D) as i32 - self.key_held(SC_A) as i32) as f32
                + self.pad_move[0];
            lx = (strafe * 127.0).round().clamp(-127.0, 127.0) as i16;
            ly = (-fwd * 127.0).round().clamp(-127.0, 127.0) as i16;
            let mdx = self.demo_mouse_dx as f32;
            let mdy = self.demo_mouse_dy as f32;
            rx = (mdx * 127.0 / 24.0 + self.pad_look[0] * 127.0)
                .round()
                .clamp(-127.0, 127.0) as i16;
            ry = (mdy * 127.0 / 24.0 + self.pad_look[1] * 127.0)
                .round()
                .clamp(-127.0, 127.0) as i16;
        }
        self.demo_mouse_dx = 0;
        self.demo_mouse_dy = 0;
        crate::demo::FrameState::from_raw_sticks(buttons, lx, ly, rx, ry, 0, 0, sim_n)
    }

    /// Translate recorded PS1 pad edges into the PC slot-screen keys while a
    /// demo has an inventory/container screen open.
    fn demo_menu_input(&mut self) {
        use crate::sdl::*;
        let cur = self.demo.cur();
        let mut edge_key = |g: &mut Game, bit: u16, sc: i32| {
            if cur.pressed(bit) {
                g.on_key(sc, false, false);
            }
        };
        if self.screen == Screen::Inventory
            || matches!(self.screen, Screen::Chest(_) | Screen::Furnace(_))
        {
            edge_key(self, button::UP, SC_UP);
            edge_key(self, button::DOWN, SC_DOWN);
            edge_key(self, button::LEFT, SC_LEFT);
            edge_key(self, button::RIGHT, SC_RIGHT);
        }
        if self.screen != Screen::World {
            if self.screen == Screen::Inventory {
                if cur.pressed(button::CROSS) {
                    self.on_key(SC_RETURN, false, false);
                }
                if cur.pressed(button::CIRCLE) {
                    self.on_key(SC_Q, false, false);
                }
                if cur.pressed(button::SQUARE) {
                    self.on_key(SC_X, false, false);
                }
                if cur.pressed(button::TRIANGLE) {
                    self.on_key(SC_T, false, false);
                }
                if cur.pressed(button::L1) {
                    self.on_key(SC_TAB, true, false);
                }
                if cur.pressed(button::R1) {
                    self.on_key(SC_TAB, false, false);
                }
            } else if matches!(self.screen, Screen::Chest(_) | Screen::Furnace(_)) {
                if cur.pressed(button::CROSS) {
                    self.on_key(SC_RETURN, false, false);
                }
                if cur.pressed(button::CIRCLE) {
                    self.on_key(SC_Q, false, false);
                }
                if cur.pressed(button::SQUARE) {
                    self.on_key(SC_X, false, false);
                }
                if cur.pressed(button::TRIANGLE) {
                    self.on_key(SC_T, false, false);
                }
            }
        }
    }

    /// Load a card/CD demo, restore its snapshot and begin playback.
    pub fn start_demo(
        &mut self,
        choice: crate::demo_run::AttractDemo,
        attract: bool,
    ) -> Result<(), &'static str> {
        let (file, h) = self.demo.load_demo_file(choice, &mut self.card)?;
        let hdr_len = crate::demo::HEADER_LEN;
        let snap_at = hdr_len + h.input_len as usize + h.sim_len as usize + h.audio_len as usize;
        let snap_end = snap_at + h.snapshot_len as usize;
        let snapshot = &file[snap_at..snap_end];
        if let Err(e) = self.restore_demo_snapshot(snapshot) {
            self.demo.reset_session();
            return Err(e);
        }
        self.apply_demo_cheats(h.flags & crate::demo::FLAG_CHEAT_MASK);
        self.demo_attract_loop = attract;
        self.demo_frame_tick = 0;
        self.hud_hidden = false;
        self.screen = Screen::World;
        self.menu_sel = 0;
        self.accum = 0.0;
        self.demo_real_reset();
        self.music.enter_world(&mut self.audio, self.music_clock);
        Ok(())
    }

    fn apply_demo_cheats(&mut self, flags: u16) {
        self.hud_hidden = flags & crate::demo::FLAG_CHEAT_HUD != 0;
        self.save.player.fly = flags & crate::demo::FLAG_CHEAT_FLY != 0;
        self.save.player.vy = 0;
        self.save.player.fall_peak = self.save.player.y;
    }

    fn capture_demo_cheats(&self) -> u16 {
        let mut f = 0u16;
        if self.hud_hidden {
            f |= crate::demo::FLAG_CHEAT_HUD;
        }
        if self.save.player.fly {
            f |= crate::demo::FLAG_CHEAT_FLY;
        }
        f
    }

    fn demo_real_reset(&mut self) {
        let center = self.pad_cal.unwrap_or([0; 4]);
        self.demo.reset_real_input(center, self.pad_cal.is_some());
        self.keys.clear();
        self.mouse = [false; 5];
        self.demo_mouse_dx = 0;
        self.demo_mouse_dy = 0;
        self.demo_pending_buttons = 0;
        self.demo_hotbar_target = None;
    }

    fn restore_demo_snapshot(&mut self, payload: &[u8]) -> Result<(), &'static str> {
        let ws = save::deserialize(payload).ok_or("BAD DEMO")?;
        mode::apply_flags(ws.flags);
        let (px, py, pz) = (ws.player.x, ws.player.y, ws.player.z);
        self.save = ws;
        self.world.clear(self.save.seed, self.save.dim);
        let bx = crate::world_to_block_x(px);
        let bz = crate::world_to_block_z(pz);
        self.world.ensure_ring_order(bx, bz, &self.save.edits, 2);
        self.has_world = true;
        self.cur_slot = None;
        self.owned = false;
        self.save_format_ok = false;
        self.unstuck_player();
        self.screen = Screen::World;
        self.inv.page = 0;
        self.inv.cat_page = 0;
        self.inv.reset_cursor();
        self.inv.clear_carry();
        self.save.player.hotbar_sync();
        self.reset_runtime_pos();
        self.save.player.pitch = self.save.player.pitch.clamp(-1024, 1024);
        self.save.player.yaw_frac = 0;
        self.save.player.pitch_frac = 0;
        self.reset_world_systems(false);
        self.dirty = false;
        self.load_armed = false;
        self.load_delete_armed = false;
        self.last_death = None;
        self.sprint_latched = false;
        self.sneak_latched = false;
        self.was_fwd = false;
        self.sprint_tap = 0;
        self.fly_tap = 0;
        self.walk_dist = 0.0;
        self.step_t = 0;
        self.bow_kick = 0;
        self.swing = 0;
        self.fish_t = 0;
        self.place_cool = 0;
        self.eat_cool = 0;
        self.mine_cool = 0;
        let _ = (py, bx, bz);
        let _ = crate::shim::take_dirty();
        self.reset_crate_globals();
        Ok(())
    }

    fn reset_crate_globals(&mut self) {
        // Cold simulation state between demo passes (matches PS1 reset_transient).
        crate::bow::reset();
        crate::sleep::cancel();
        crate::shim::clear_queues();
        #[cfg(not(test))]
        crate::redstone::reset();
    }

    fn leave_demo_to_title(&mut self, notice: &str) {
        self.demo.reset_session();
        self.demo_attract_loop = false;
        self.has_world = false;
        self.title_vista_ready = false;
        self.cur_slot = None;
        self.owned = false;
        self.accum = 0.0;
        self.screen = Screen::Title;
        self.menu_sel = 0;
        self.keys.clear();
        self.mouse = [false; 5];
        mode::reset();
        self.music.jukebox_stop(&mut self.audio, self.music_clock);
        self.music.enter_title(&mut self.audio, self.music_clock);
        if !notice.is_empty() {
            self.title_notice = notice.to_string();
            self.title_notice_t = 180;
        }
    }

    fn chain_attract_demo(&mut self) {
        let seed = self
            .title_t
            .wrapping_mul(2_654_435_761)
            ^ self.music_clock as u32;
        match self.demo.pick_title_attract(seed, &mut self.card) {
            Some(choice) => {
                // Reset the previous demo's runtime state and load the next.
                self.demo.reset_session();
                if let Err(e) = self.start_demo(choice, true) {
                    self.leave_demo_to_title(e);
                }
            }
            None => {
                let msg = if crate::demo_run::DemoRun::disc_present() {
                    ""
                } else {
                    "DEMO STOPPED: REINSERT GAME DISC"
                };
                self.leave_demo_to_title(msg);
            }
        }
    }

    /// Pause > RECORD DEMO preflight and clean-reload start.
    pub fn start_record_flow(&mut self) -> Result<(), &'static str> {
        if self.demo.recording() || self.demo.playing() || !self.has_world {
            return Ok(());
        }
        crate::layout::reset();
        if self.save.regions >= 2 {
            return Err("DEMO NEEDS AN ENDLESS WORLD");
        }
        if !crate::demo_run::DemoRun::disc_present() {
            return Err("INSERT GAME DISC TO RECORD DEMO");
        }
        let demo_list = save::demos(&mut self.card);
        if !demo_list.card {
            return Err("INSERT A FORMATTED MEMORY CARD");
        }
        let free = demo_list.free;
        self.prepare_save_state();
        let snapshot = save::serialize(&self.save);
        if snapshot.len() > 32768 {
            return Err("WORLD TOO LARGE FOR DEMO");
        }
        let Some(min) = crate::demo::min_blocks(snapshot.len()) else {
            return Err("WORLD TOO LARGE FOR DEMO");
        };
        let max = crate::demo::MAX_BLOCKS.min(free);
        if max < min {
            return Err("MEMORY CARD FULL");
        }
        self.demo_choice_sel = min;
        self.screen = Screen::DemoBlocks {
            min,
            max,
            free,
            snapshot_len: snapshot.len(),
            chosen: min,
        };
        Ok(())
    }

    /// Confirm the block budget, clean-reload the snapshot and start capture.
    pub fn confirm_record_blocks(&mut self, chosen: usize) {
        self.prepare_save_state();
        let snapshot = save::serialize(&self.save);
        let cheats = self.capture_demo_cheats();
        let look_x = self.settings.look_speed_percent.clamp(25, 200);
        let look_y = if self.settings.game_bytes[1] == 0 {
            100
        } else {
            self.settings.game_bytes[1].clamp(25, 200)
        };
        let mut flags = 0u8;
        if self.settings.invert_y() {
            flags |= crate::demo::PROFILE_INVERT_Y;
        }
        let gf = self.settings.game_flags();
        if gf & (1 << 5) != 0 {
            flags |= crate::demo::PROFILE_SPRINT_TOGGLE;
        }
        if gf & (1 << 6) != 0 {
            flags |= crate::demo::PROFILE_SNEAK_TOGGLE;
        }
        if gf & (1 << 3) != 0 {
            flags |= crate::demo::PROFILE_BOBBING;
        }
        let name = self.save.name;
        if self.restore_demo_snapshot(&snapshot).is_err() {
            self.toast("DEMO PREPARATION FAILED");
            self.screen = Screen::Pause;
            return;
        }
        if !self
            .demo
            .begin_recording(snapshot, chosen as u8, cheats, look_x, look_y, flags, name)
        {
            self.toast("DEMO PREPARATION FAILED");
            self.screen = Screen::Pause;
            return;
        }
        self.apply_demo_cheats(cheats);
        self.screen = Screen::World;
        self.music.enter_world(&mut self.audio, self.music_clock);
        self.demo_mouse_dx = 0;
        self.demo_mouse_dy = 0;
        self.demo_real_reset();
    }

    /// Finish and optionally save/discard the active recording.
    pub fn finish_recording(&mut self, save_it: bool) {
        let file = if save_it {
            self.demo.assemble_recording()
        } else {
            None
        };
        if save_it {
            if let Some(data) = file {
                match save::write_demo(&mut self.card, data) {
                    Ok(_) => {
                        self.toast("DEMO SAVED");
                        self.save_msg = "DEMO SAVED".into();
                    }
                    Err(e) => {
                        self.toast(e);
                        self.save_msg = e.into();
                    }
                }
            } else {
                self.demo.cancel_recording();
                self.toast("DEMO SAVE FAILED");
            }
        } else {
            self.demo.cancel_recording();
            self.toast("DEMO DISCARDED");
        }
        self.demo_real_reset();
        self.screen = Screen::Pause;
        self.menu_sel = 0;
    }

    /// End recording before a card action: returns true when the action may
    /// proceed (discard/chosen), false when cancelled.
    fn record_action_allows(&mut self) -> bool {
        if !self.demo.recording() {
            return true;
        }
        self.demo_choice_sel = 0;
        self.screen = Screen::RecordChoice { kind: 2 };
        false
    }

    fn key_held(&self, sc: i32) -> bool {
        self.keys.contains(&sc)
    }

    fn semantic(&self) -> bool {
        self.demo.input_semantic()
    }
    fn s_pressed(&self, bit: u16) -> bool {
        self.demo.cur().pressed(bit)
    }
    fn s_held(&self, bit: u16) -> bool {
        self.demo.cur().held(bit)
    }
    fn in_attack_down(&self) -> bool {
        if self.semantic() {
            self.s_held(button::R2)
        } else {
            self.mouse[1] || self.pad_attack
        }
    }
    fn in_attack_edge(&self) -> bool {
        if self.semantic() {
            self.s_pressed(button::R2)
        } else {
            (self.mouse[1] && !self.mouse_prev[1]) || (self.pad_attack && !self.pad_attack_prev)
        }
    }
    fn in_use_down(&self) -> bool {
        if self.semantic() {
            self.s_held(button::L2)
        } else {
            self.mouse[3] || self.pad_use
        }
    }
    fn in_use_edge(&self) -> bool {
        if self.semantic() {
            self.s_pressed(button::L2)
        } else {
            (self.mouse[3] && !self.mouse_prev[3]) || (self.pad_use && !self.pad_use_prev)
        }
    }
    fn in_pick_edge(&self) -> bool {
        if self.semantic() {
            self.s_pressed(button::R3)
        } else {
            (self.mouse[2] && !self.mouse_prev[2]) || (self.pad_pick && !self.pad_pick_prev)
        }
    }

    /// PS1 button semantics from the recorded/replayed pad, processed once
    /// per demo frame even when sim_n == 0 (hotbar/L1/R1 synthetic frames).
    fn demo_button_actions(&mut self) {
        if !self.demo.playing() || self.screen != Screen::World {
            return;
        }
        let l = self.s_pressed(button::L1);
        let r = self.s_pressed(button::R1);
        if (l && self.s_held(button::R1)) || (r && self.s_held(button::L1)) {
            self.swap_offhand();
        } else if r {
            let cur = self.save.player.stock.selected as usize;
            self.select_hotbar((cur + 1) % inventory::HOTBAR_SLOTS);
        } else if l {
            let cur = self.save.player.stock.selected as usize;
            self.select_hotbar((cur + inventory::HOTBAR_SLOTS - 1) % inventory::HOTBAR_SLOTS);
        }
        if self.s_pressed(button::SELECT) {
            self.drop_selected();
        }
        if self.s_pressed(button::TRIANGLE) {
            self.open_inventory(false);
            self.inv.page = 1;
        } else if self.s_pressed(button::SQUARE) {
            self.open_inventory(false);
            self.inv.page = 2;
        }
    }

    fn tick_world(&mut self) {
        self.game_tick += 1;
        let control = self.screen == Screen::World;
        if self.swing > 0 {
            self.swing -= 1;
        }

        if control {
            if self.semantic() {
                // PS1 update_player look curve, evaluated on the recorded/decoded
                // semantic right stick with the profile captured at record time.
                const LOOK_YAW_Q8: i32 = crate::units::dps_q8(117);
                const LOOK_PITCH_Q8: i32 = crate::units::dps_q8(98);
                let cur = self.demo.cur();
                let (rx, ry) = (cur.right.0 as i32, cur.right.1 as i32);
                let curve = |v: i32| v * (127 + v.abs()) / 254;
                let lp = self.demo.look_speed_x();
                let lpy = self.demo.look_speed_y();
                let yaw_q8 = LOOK_YAW_Q8 * curve(rx) / 127 * lp / 100;
                let mut pitch_q8 = -(LOOK_PITCH_Q8 * curve(ry) / 127 * lpy / 100);
                if self.demo.invert_y() {
                    pitch_q8 = -pitch_q8;
                }
                let p = &mut self.save.player;
                let yq = yaw_q8 + p.yaw_frac;
                p.yaw_frac = yq & 255;
                p.yaw = ((p.yaw as i32 + (yq >> 8)) & 0x0FFF) as u16;
                let pq = pitch_q8 + p.pitch_frac;
                p.pitch_frac = pq & 255;
                p.pitch = (p.pitch as i32 + (pq >> 8)).clamp(-1024, 1024) as i16;
            } else if self.pad_look[0] != 0.0 || self.pad_look[1] != 0.0 {
                let pct = self.settings.look_speed_percent as f32 / 100.0;
                let pct_y = if self.settings.game_bytes[1] == 0 {
                    1.0
                } else {
                    self.settings.game_bytes[1] as f32 / 100.0
                };
                let inv = self.settings.invert_y();
                let yaw_d = self.pad_look[0] * 16.0 * pct;
                let pitch_d = self.pad_look[1] * 12.0 * pct_y * if inv { 1.0 } else { -1.0 };
                let p = &mut self.save.player;
                p.yaw = (((p.yaw as f32 + yaw_d).rem_euclid(4096.0)) as u16) & 0x0FFF;
                p.pitch = ((p.pitch as f32 + pitch_d).clamp(-1024.0, 1024.0)) as i16;
            }
        }
        if !mode::time_locked() {
            self.save.day = self.save.day.wrapping_add(1);
            if self.save.day >= DAY_LEN {
                self.save.day -= DAY_LEN;
            }
        }
        let p_dim = self.world.dim;
        let pbx = crate::world_to_block_x(self.save.player.x);
        let pbz = crate::world_to_block_z(self.save.player.z);
        // Keep the 5x5 ring loaded around the player.
        self.world.ensure_around(pbx, pbz, &self.save.edits, 2);

        // --- movement ---
        let yaw_rad = self.save.player.yaw as f32 * std::f32::consts::TAU / 4096.0;
        let (sy, cy) = yaw_rad.sin_cos();
        let semantic = self.semantic();
        let (fwd, strafe) = if !control {
            (0.0, 0.0)
        } else if semantic {
            let cur = self.demo.cur();
            (
                (-(cur.left.1 as f32) / 127.0).clamp(-1.0, 1.0),
                (cur.left.0 as f32 / 127.0).clamp(-1.0, 1.0),
            )
        } else {
            (
                ((self.key_held(SC_W) as i32 - self.key_held(SC_S) as i32) as f32
                    - self.pad_move[1])
                    .clamp(-1.0, 1.0),
                ((self.key_held(SC_D) as i32 - self.key_held(SC_A) as i32) as f32
                    + self.pad_move[0])
                    .clamp(-1.0, 1.0),
            )
        };
        let flags = self.settings.game_flags();
        let (sneak_held, sneak) = if !control {
            (false, false)
        } else if semantic {
            let held = self.s_held(button::CIRCLE);
            if self.demo.sneak_toggle() {
                if self.s_pressed(button::CIRCLE) {
                    self.sneak_latched = !self.sneak_latched;
                }
                (false, self.sneak_latched)
            } else {
                self.sneak_latched = false;
                (held, held)
            }
        } else {
            let held = self.key_held(sdl::SC_LSHIFT)
                || self.key_held(sdl::SC_RSHIFT)
                || self.pad_sneak;
            let on = if flags & (1 << 6) != 0 {
                self.sneak_latched
            } else {
                self.sneak_latched = false;
                held
            };
            (held, on)
        };
        self.save.player.sneaking = sneak && !self.save.player.fly;
        let ctrl_sprint = control
            && (self.key_held(sdl::SC_LCTRL)
                || self.key_held(sdl::SC_RCTRL)
                || self.pad_sprint);
        let fwd_down = fwd > 0.5;
        if !control {
            // Menu open: no steering/sprint latch changes.
        } else if semantic {
            if self.s_pressed(button::L3) {
                if self.demo.sprint_toggle() {
                    self.sprint_latched = !self.sprint_latched;
                } else {
                    self.sprint_latched = true;
                }
            }
            if !self.demo.sprint_toggle() && !fwd_down {
                self.sprint_latched = false;
            }
        } else {
            if flags & (1 << 5) == 0 {
                self.sprint_latched = false;
            }
            // double-tap forward sprint
            if fwd_down && !self.was_fwd {
                self.sprint_tap = 16;
            }
            if self.sprint_tap > 0 {
                self.sprint_tap -= 1;
            }
        }
        self.was_fwd = fwd_down;
        let latch = if semantic {
            self.sprint_latched
        } else if flags & (1 << 5) != 0 {
            self.sprint_latched
        } else {
            ctrl_sprint
        };
        let mut sprint = control && (latch || (fwd_down && self.sprint_tap > 0 && false));
        if !fwd_down {
            sprint = false;
        }
        if self.save.player.food <= 6 && !mode::creative() {
            sprint = false;
        }
        self.save.player.sprinting = sprint;

        // Sneaking (Shift / gamepad B / Circle) leaves a boat or minecart.
        let dismount_now = control
            && if semantic {
                self.s_pressed(button::CIRCLE)
            } else {
                sneak_held
            };
        if self.riding >= 0 && dismount_now {
            let save = &mut self.save;
            crate::vehicle::dismount(&save.vehicles, &mut save.player, &mut self.riding);
            self.sync_ride();
            self.audio.play(12);
        }
        let fwd_i = (fwd * 127.0).round() as i32;
        let strafe_i = (strafe * 127.0).round() as i32;
        crate::vehicle::tick(
            &self.world,
            &mut self.save,
            &mut self.riding,
            fwd_i,
            strafe_i,
        );
        let riding = self.riding >= 0;
        if riding {
            self.save.player.sprinting = false;
            self.save.player.sneaking = false;
        }
        let move_dist;
        if riding {
            self.sync_ride();
            move_dist = 0.0;
            self.save.player.hotbar_sync();
        } else {
        let in_water = self.world.in_water_body(self.save.player.x, self.save.player.y, self.save.player.z);
        let at_ladder = self.world.at_ladder(self.save.player.x, self.save.player.y, self.save.player.z);
        let mut speed = 4.6; // world units per sim tick (4.3 blocks/s * 64 / 60)
        if self.save.player.fly {
            speed = 11.6;
            if sprint {
                speed = 21.0;
            }
        } else if in_water {
            speed = 2.2;
            if sprint {
                speed = 3.9;
            }
        } else if sneak {
            speed = 1.4;
        } else if sprint {
            speed = 6.0;
        }
        if crate::bow::drawing() {
            speed *= 0.2;
        }
        if self.save.player.eff_speed > 0 {
            speed *= 1.2;
        }
        let mut vx = (sy * fwd + cy * strafe) * speed;
        let mut vz = (cy * fwd - sy * strafe) * speed;
        let mag = (vx * vx + vz * vz).sqrt();
        if mag > speed && mag > 0.001 {
            vx = vx / mag * speed;
            vz = vz / mag * speed;
        }
        let old_x = self.xf;
        let old_z = self.zf;
        // Move x then z with collision, auto-stepping up half-blocks (slabs
        // and stairs). Only a grounded, non-flying player steps, and at most
        // once per tick so a diagonal corner cannot climb a full block.
        let mut stepped = false;
        if vx != 0.0 {
            let nx = self.xf + vx;
            let nx_i = nx.round() as i32;
            let feet = self.yf.round() as i32;
            let z_i = self.zf.round() as i32;
            if !self.world.aabb_collides(nx_i, feet, z_i) {
                self.xf = nx;
            } else if self.on_ground
                && !self.save.player.fly
                && !stepped
                && self.world.can_step_up(nx_i, feet, z_i)
            {
                self.xf = nx;
                self.yf = (feet + BLOCK / 2) as f32;
                self.vy = 0.0;
                self.on_ground = true;
                stepped = true;
            }
        }
        if vz != 0.0 {
            let nz = self.zf + vz;
            let x_i = self.xf.round() as i32;
            let feet = self.yf.round() as i32;
            let nz_i = nz.round() as i32;
            if !self.world.aabb_collides(x_i, feet, nz_i) {
                self.zf = nz;
            } else if self.on_ground
                && !self.save.player.fly
                && !stepped
                && self.world.can_step_up(x_i, feet, nz_i)
            {
                self.zf = nz;
                self.yf = (feet + BLOCK / 2) as f32;
                self.vy = 0.0;
                self.on_ground = true;
                stepped = true;
            }
        }
        move_dist = ((self.xf - old_x).powi(2) + (self.zf - old_z).powi(2)).sqrt();
        self.walk_dist += move_dist;
        if self.on_ground && move_dist > 0.1 && !self.save.player.fly {
            self.step_t += 1;
            if self.step_t >= 14 {
                self.step_t = 0;
                let below = self
                    .world
                    .get(p_dim, pbx, crate::world_to_block_y(self.save.player.y - 1), pbz);
                let snd = self.audio.step(below);
                self.audio.play(snd);
            }
        }

        // Vertical movement.
        let space = control
            && if self.semantic() {
                self.s_held(button::CROSS)
            } else {
                self.key_held(SC_SPACE) || self.pad_jump
            };
        let space_press = space && !self.jump_was_down;
        // Creative fly: double-tap jump, like the PS1 game's double-tap Cross.
        if mode::creative() && space_press {
            if self.fly_tap > 0 {
                self.save.player.fly = !self.save.player.fly;
                self.fly_tap = 0;
                self.vy = 0.0;
                self.save.player.fall_peak = self.yf.round() as i32;
                self.toast = if self.save.player.fly { "FLYING".into() } else { "WALKING".into() };
                self.toast_t = 70;
            } else {
                self.fly_tap = 12;
            }
        } else if self.fly_tap > 0 {
            self.fly_tap -= 1;
        }
        if self.save.player.fly {
            let mut vyv = 0.0;
            if space {
                vyv += 7.5;
            }
            if sneak {
                vyv -= 7.5;
            }
            self.vy = vyv;
            self.apply_vertical();
        } else {
            if in_water || at_ladder {
                self.vy = if space {
                    if in_water { 3.2 } else { 4.0 }
                } else if self.vy > -2.0 {
                    self.vy - 0.35
                } else {
                    self.vy.max(-2.0)
                };
                if at_ladder && sneak {
                    self.vy = -3.0;
                }
            } else {
                if space && self.on_ground {
                    self.vy = 9.6;
                    self.on_ground = false;
                }
                self.vy -= 0.57;
                if self.vy < -40.0 {
                    self.vy = -40.0;
                }
            }
            self.apply_vertical();
        }
        self.jump_was_down = space;

        // Sync player position.
        self.save.player.x = self.xf.round() as i32;
        self.save.player.y = self.yf.round() as i32;
        self.save.player.z = self.zf.round() as i32;
        self.save.player.hotbar_sync();
        }

        // Update camera pick.
        let cam = render::Camera::from_player(&self.save.player);
        let (fx, fy, fz) = cam.forward();
        self.pick = if control {
            self.world
                .raycast(
                    self.save.player.x,
                    self.save.player.y + EYE_HEIGHT,
                    self.save.player.z,
                    fx,
                    fy,
                    fz,
                    4.5 * BLOCK as f32,
                )
                .unwrap_or(Pick::NONE)
        } else {
            Pick::NONE
        };
        let middle_pressed = control && self.in_pick_edge();
        if middle_pressed {
            self.pick_block();
        }

        // --- mob crosshair target / attack / bow ---
        let p_yaw = self.save.player.yaw;
        let p_pitch = self.save.player.pitch as u16;
        let (syq, cyq) = (sin_q12(p_yaw), cos_q12(p_yaw));
        let (spq, cpq) = (sin_q12(p_pitch), cos_q12(p_pitch));
        let dxq = (syq * cpq) >> 12;
        let dyq = spq;
        let dzq = (cyq * cpq) >> 12;
        let vehicle_target = if self.riding < 0 {
            let dim = self.world.dim;
            crate::vehicle::ray_pick(
                &self.save.vehicles,
                dim,
                self.save.player.x,
                self.save.player.y + EYE_HEIGHT,
                self.save.player.z,
                dxq,
                dyq,
                dzq,
                (4.5 * BLOCK as f32) as i32,
            )
            .or_else(|| {
                if self.pick.hit {
                    crate::vehicle::near_pick(&self.save.vehicles, &self.pick, dim)
                } else {
                    None
                }
            })
        } else {
            None
        };
        let mob_target = crate::mob::ray_pick(
            self.save.player.x,
            self.save.player.y + EYE_HEIGHT,
            self.save.player.z,
            dxq,
            dyq,
            dzq,
            (4.5 * BLOCK as f32) as i32,
        );
        let attack_down = control && self.in_attack_down();
        let left_pressed = control && self.in_attack_edge();
        let use_down = control && self.in_use_down();
        let right_pressed = control && self.in_use_edge();
        if left_pressed || right_pressed {
            self.swing = 8;
        }
        let right_down = use_down;
        self.save.player.attack_t = self.save.player.attack_t.saturating_add(1);
        if self.bow_kick > 0 {
            self.bow_kick -= 1;
        }

        let bow_sel = self.held_item() == crate::BOW;
        if bow_sel || crate::bow::drawing() {
            let arrows = self.inv_count(crate::ARROW) > 0 || mode::creative();
            let usable = arrows && !right_pressed && self.screen == Screen::World;
            let _ = usable;
            match crate::bow::update(bow_sel, arrows, right_pressed, right_down, 1) {
                crate::bow::Event::Loose(power) => {
                    if !mode::creative() {
                        self.save.player.inv_take(crate::ARROW);
                    }
                    crate::mob::player_shoot(
                        self.save.player.x,
                        self.save.player.y + EYE_HEIGHT,
                        self.save.player.z,
                        dxq,
                        dyq,
                        dzq,
                        power,
                    );
                    self.wear_item(crate::BOW);
                    self.audio.play(25);
                    self.bow_kick = 6;
                    self.save.player.hotbar_sync();
                }
                _ => {}
            }
        }

        if left_pressed {
            if let Some(t) = mob_target {
                let dmg = self.melee_damage();
                let px = self.save.player.x;
                let pz = self.save.player.z;
                let hit = if dmg > 0 {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    crate::mob::strike(t, px, pz, dmg)
                } else {
                    false
                };
                self.save.player.attack_t = 0;
                if hit {
                    self.save.player.exhaustion += EXH_ATTACK;
                    self.audio.play(9);
                    let (w, _t) = self.held_tool();
                    if w != TOOL_NONE {
                        self.wear_tool(w, 1);
                    }
                    self.save.player.hotbar_sync();
                }
            } else if let Some(vi) = vehicle_target {
                if let Some((item, vx, vy, vz)) = crate::vehicle::break_vehicle(
                    &mut self.save.vehicles,
                    &mut self.riding,
                    vi,
                ) {
                    self.sim.spawn_drop(vx, vy, vz, item, 1, self.game_tick as u32 ^ 0x55);
                    self.audio.play(self.audio.break_snd());
                    self.place_cool = 4;
                }
            }
        }

        // --- mining / using ---
        if self.mine_cool > 0 {
            self.mine_cool -= 1;
        }
        if self.place_cool > 0 {
            self.place_cool -= 1;
        }
        if self.eat_cool > 0 {
            self.eat_cool -= 1;
        }
        if attack_down
            && mob_target.is_none()
            && vehicle_target.is_none()
            && self.pick.hit
            && self.mine_cool == 0
        {
            self.tick_mining();
        } else {
            self.mine_progress = 0;
            self.mine_target = (i32::MIN, i32::MIN, i32::MIN);
        }
        if right_down && !bow_sel && !crate::bow::drawing() && self.place_cool == 0 && self.screen == Screen::World {
            let swapped = self.maybe_swap_offhand_for_place();
            self.use_or_place();
            if swapped {
                self.swap_hand_stacks();
            }
            self.place_cool = 4;
        }

        // --- world simulation: mobs, TNT/blasts, fire, fluids, redstone,
        // weather, crops, drops ---
        let day = self.save.day % DAY_LEN;
        let (sim_dmg, travel) = self.sim.tick(&mut self.world, &mut self.save, day);
        if sim_dmg > 0 {
            self.hurt(sim_dmg);
        }
        if travel {
            let target = {
                let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                self.sim.portal_target(&self.save.player)
            };
            self.travel_to(target);
        }
        // Sleep state machine: fade, skip to morning, weather clears.
        crate::sleep::tick(1);
        if crate::sleep::take_skip() {
            if !mode::time_locked() {
                let d = self.save.day % DAY_LEN;
                if d != 0 {
                    self.save.day += DAY_LEN - d;
                }
            }
            if self.sim.raining() {
                self.sim.sleep_clear();
            }
            self.toast = "SLEPT UNTIL MORNING".into();
            self.toast_t = 100;
        }
        // Environmental survival (hunger, lava/fire/drowning/cactus, potions).
        self.update_survival(sprint, move_dist);
        if self.save.player.health <= 0 && self.screen != Screen::Dead {
            let p = &self.save.player;
            self.last_death = Some((
                self.world.dim,
                crate::world_to_block_x(p.x),
                crate::world_to_block_y(p.y),
                crate::world_to_block_z(p.z),
            ));
            self.screen = Screen::Dead;
            self.audio.play(9);
        }

        // --- furnace smelting ---
        self.tick_furnaces();

        // Keep the cached selected item kind in sync with the real stack.
        self.save.player.hotbar_sync();
        // Fishing line countdown.
        if self.held_item() == crate::FISHING_ROD {
            if self.fish_t > 0 {
                self.fish_t -= 1;
                if self.fish_t == 0 {
                    self.give_item(crate::RAW_FISH, 1);
                    self.wear_item(crate::FISHING_ROD);
                    self.save.player.hotbar_sync();
                    self.audio.play(22);
                }
            }
        } else {
            self.fish_t = 0;
        }
        if crate::shim::take_dirty() {
            self.dirty = true;
        }
        self.drain_sounds();
        self.mouse_prev = self.mouse;
        self.pad_attack_prev = self.pad_attack;
        self.pad_use_prev = self.pad_use;
        self.pad_pick_prev = self.pad_pick;
    }

    fn sync_ride(&mut self) {
        let p = &self.save.player;
        self.xf = p.x as f32;
        self.yf = p.y as f32;
        self.zf = p.z as f32;
        self.vy = 0.0;
        self.on_ground = true;
    }

    fn settle_rails(&mut self, dim: u8, x: i32, y: i32, z: i32) {
        let mut cells = [(0i32, 0i32, 0i32, 0u8, 0i32); 9];
        let mut n = 0usize;
        cells[n] = (x, y, z, 0, 0);
        n += 1;
        for d in 0..4u8 {
            let nx = x + bstate::FDX[d as usize];
            let nz = z + bstate::FDZ[d as usize];
            cells[n] = (nx, y, nz, 0, 0);
            n += 1;
            if y > 0 {
                cells[n] = (nx, y - 1, nz, 0, 0);
                n += 1;
            }
        }
        for i in 0..n {
            let (cx, cy, cz, _, _) = cells[i];
            if cy < 0 || cy >= crate::terrain::CH {
                continue;
            }
            let b = self.world.get(dim, cx, cy, cz);
            if !bstate::is_rail(b) {
                continue;
            }
            let cur = bstate::rail_state(b);
            let want = crate::vehicle::rail_desired_state(&self.world, dim, cx, cy, cz, cur);
            if want != cur {
                let nb = bstate::rail(want);
                let _ = self.record_set(cx, cy, cz, nb);
            }
        }
    }

    fn apply_vertical(&mut self) {
        let cx = self.xf.round() as i32;
        let cz = self.zf.round() as i32;
        let ny = self.yf + self.vy;
        let was_on_ground = self.on_ground;
        if !self
            .world
            .aabb_collides(cx, ny.round() as i32, cz)
        {
            self.yf = ny;
            self.on_ground = false;
        } else {
            if self.vy < 0.0 {
                // Binary-search the highest free position between here and ny.
                let (mut lo, mut hi) = (self.yf, ny);
                if self.world.aabb_collides(cx, lo.round() as i32, cz) {
                    lo = lo.max(ny);
                } else {
                    for _ in 0..12 {
                        let mid = (lo + hi) * 0.5;
                        if self.world.aabb_collides(cx, mid.round() as i32, cz) {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                }
                self.yf = lo;
                let fall_peak = self.save.player.fall_peak;
                let fell = (fall_peak - self.yf.round() as i32) / BLOCK;
                if !was_on_ground && fell > 3 && !mode::creative() {
                    let dmg = (fell - 3).min(20);
                    self.hurt(dmg);
                }
                self.save.player.fall_peak = self.yf.round() as i32;
                self.on_ground = true;
            } else {
                self.on_ground = false;
            }
            self.vy = 0.0;
        }
        if !self.on_ground && self.yf.round() as i32 > self.save.player.fall_peak {
            self.save.player.fall_peak = self.yf.round() as i32;
        }
        // Keep above the void.
        if self.yf < -2048.0 {
            if self.world.dim != 0 {
                self.world.dim = 0;
                self.save.dim = 0;
                self.save.player.x = self.save.respawn_bx * BLOCK + 32;
                self.save.player.z = self.save.respawn_bz * BLOCK + 32;
                self.save.player.y = 50 * BLOCK;
                self.xf = self.save.player.x as f32;
                self.yf = self.save.player.y as f32;
                self.zf = self.save.player.z as f32;
                self.vy = 0.0;
            } else {
                self.hurt(20);
                self.yf = 60.0 * BLOCK as f32;
                self.vy = 0.0;
            }
        }
    }

    fn hurt(&mut self, dmg: i32) {
        let taken = take_hit_player(&mut self.save.player, dmg, false);
        if taken > 0 {
            self.hurt_flash = 12;
            self.audio.play(9);
            crate::sleep::cancel();
        }
    }

    fn respawn(&mut self) {
        let bx = self.save.respawn_bx;
        let bz = self.save.respawn_bz;
        self.world.dim = 0;
        self.save.dim = 0;
        self.world
            .ensure_chunk(crate::floor_div(bx, 16), crate::floor_div(bz, 16), &self.save.edits);
        let h = self.world.surface_y(0, bx, bz);
        // The inventory survives death, so worn armor goes back into the pack
        // first (overflow drops at the player, matching PS1 take_all_off).
        let armor = self.save.player.stock.armor;
        self.save.player.stock.armor = [ItemStack::EMPTY; inventory::ARMOR_SLOTS];
        for st in armor {
            if !st.is_empty() {
                let left = self.save.player.inv_give_stack(st);
                if !left.is_empty() {
                    self.drop_stack_at_player(left, st.item as u32);
                }
            }
        }
        let p = &mut self.save.player;
        p.x = bx * BLOCK + 32;
        p.y = h * BLOCK;
        p.z = bz * BLOCK + 32;
        p.health = MAX_HEALTH;
        p.food = MAX_FOOD;
        p.saturation = SPAWN_SATURATION;
        p.exhaustion = 0;
        p.air = MAX_AIR;
        p.burn = 0;
        p.hurt_cd = 0;
        p.hazard_t = 0;
        p.last_hurt = 0;
        p.eff_speed = 0;
        p.eff_strength = 0;
        p.eff_regen = 0;
        p.eff_fire = 0;
        crate::sleep::cancel();
        crate::bow::reset();
        self.unstuck_player();
        self.reset_runtime_pos();
        self.sprint_latched = false;
        self.sneak_latched = false;
        self.screen = Screen::World;
        self.dirty = true;
        self.toast = if let Some((_, dx, dy, dz)) = self.last_death {
            format!("RESPAWNED - DIED AT {} {} {}", dx, dy, dz)
        } else {
            "RESPAWNED".into()
        };
        self.toast_t = 160;
    }

    fn tick_mining(&mut self) {
        let pick = self.pick;
        let b = self.world.get(self.world.dim, pick.bx, pick.by, pick.bz);
        if b == AIR {
            return;
        }
        let target = (pick.bx, pick.by, pick.bz);
        if self.mine_target != target {
            self.mine_target = target;
            self.mine_progress = 0;
            let wet_head = crate::is_water(self.world.get(
                self.world.dim,
                crate::world_to_block_x(self.save.player.x),
                crate::world_to_block_y(self.save.player.y + EYE_HEIGHT),
                crate::world_to_block_z(self.save.player.z),
            ));
            self.mine_total =
                blocks::break_ticks(&self.save.player, b, wet_head, self.on_ground);
            if self.mine_total == 0 {
                self.break_block(pick.bx, pick.by, pick.bz);
                self.mine_cool = 6;
                return;
            }
        }
        if self.mine_total == 0 {
            self.break_block(pick.bx, pick.by, pick.bz);
            self.mine_cool = 6;
            return;
        }
        self.mine_progress += 1;
        self.dig_snd_t += 1;
        if self.dig_snd_t >= 14 {
            self.dig_snd_t = 0;
            let snd = self.audio.dig(b);
            self.audio.play(snd);
        }
        if self.mine_progress >= self.mine_total {
            self.break_block(pick.bx, pick.by, pick.bz);
            self.mine_progress = 0;
            self.mine_target = (i32::MIN, i32::MIN, i32::MIN);
            if mode::creative() {
                self.mine_cool = 6;
            }
        }
    }

    fn edit_ok(&mut self, dim: u8, x: i32, y: i32, z: i32) -> bool {
        if y < 0 || y >= crate::terrain::CH {
            return false;
        }
        if self.save.edits.get(dim, x, y, z).is_none() && self.save.edits.room() == 0 {
            self.toast = "WORLD EDIT LIMIT".into();
            self.toast_t = 120;
            return false;
        }
        true
    }

    fn record_edit(&mut self, dim: u8, x: i32, y: i32, z: i32, b: u8) -> bool {
        self.dirty = true;
        self.save.edits.record(dim, x, y, z, b)
    }

    fn record_set(&mut self, x: i32, y: i32, z: i32, b: u8) -> bool {
        let dim = self.world.dim;
        if !self.edit_ok(dim, x, y, z) {
            return false;
        }
        let old = self.world.get(dim, x, y, z);
        self.world.set(dim, x, y, z, b);
        let ok = self.record_edit(dim, x, y, z, b);
        if let Some(ob) = self.save.edits.get(dim, x, y, z) {
            let _ = ob;
        }
        if bstate::is_sign(old) && (!bstate::is_sign(b) || bstate::sign_slot(old) != bstate::sign_slot(b)) {
            self.save.signs.free_slot(bstate::sign_slot(old));
        }
        self.sim.note_block(x, y, z, b);
        self.sim.redstone.mark_dirty();
        {
            let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
            self.sim.wake_fluid(x, y, z);
            if b != AIR && b != crate::WATER && b != crate::LAVA {
                self.sim.push_drops_up(x, y, z);
            }
        }
        ok
    }

    fn break_block(&mut self, x: i32, y: i32, z: i32) {
        let dim = self.world.dim;
        let b = self.world.get(dim, x, y, z);
        if b == AIR || blocks::block_hardness100(b) < 0 {
            return;
        }
        self.dirty = true;
        let k = kind_of(b);
        let harvest = blocks::can_harvest(&self.save.player, b);
        let seed = (x ^ y ^ z) as u32;
        let mut drop = |item: u8, count: u16, salt: u32| {
            if item != AIR && count > 0 {
                self.sim.spawn_drop(
                    x * BLOCK + BLOCK / 2,
                    y * BLOCK + BLOCK / 4,
                    z * BLOCK + BLOCK / 2,
                    item,
                    count,
                    seed ^ salt,
                );
            }
        };
        if harvest {
            if k == crate::WHEAT_RIPE {
                drop(crate::WHEAT_ITEM, 1, 1);
                drop(crate::SEEDS, 1, 2);
            } else if k == crate::WHEAT {
                drop(crate::SEEDS, 1, 3);
            } else if k == crate::LEAVES {
                if seed % 20 == 0 {
                    drop(crate::SAPLING, 1, 4);
                }
            } else if k == crate::TALL_GRASS {
                if seed % 8 == 0 {
                    drop(crate::SEEDS, 1, 5);
                }
            } else if k != crate::GLASS {
                let item = blocks::drop_of(b);
                drop(item, 1, 6);
            }
        }
        if harvest && !mode::creative() {
            let roll = self.game_tick.wrapping_mul(2_654_435_761) >> 16;
            self.save.player.xp += match k {
                crate::COAL_ORE => (roll % 3) as i32,
                crate::DIAMOND_ORE => 3 + (roll % 5) as i32,
                _ => 0,
            };
        }
        // Paired half-blocks.
        if bstate::is_door(b) {
            let other_y = if bstate::door_upper(b) { y - 1 } else { y + 1 };
            if bstate::is_door(self.world.get(dim, x, other_y, z)) {
                self.world.set(dim, x, other_y, z, AIR);
                let _ = self.record_edit(dim, x, other_y, z, AIR);
                self.sim.note_block(x, other_y, z, AIR);
            }
        } else if bstate::is_bed(b) {
            let f = bstate::bed_facing(b);
            let head = bstate::bed_head(b);
            let (ox, oz) = if head {
                (-bstate::FDX[f as usize], -bstate::FDZ[f as usize])
            } else {
                (bstate::FDX[f as usize], bstate::FDZ[f as usize])
            };
            if bstate::is_bed(self.world.get(dim, x + ox, y, z + oz)) {
                self.world.set(dim, x + ox, y, z + oz, AIR);
                let _ = self.record_edit(dim, x + ox, y, z + oz, AIR);
                self.sim.note_block(x + ox, y, z + oz, AIR);
            }
        } else if k == CHEST {
            if let Some(i) = self
                .save
                .chests
                .iter()
                .position(|c| c.x == x && c.y == y && c.z == z && c.dim == dim)
            {
                let slots = self.save.chests[i].slots;
                for st in slots {
                    if st.is_empty() {
                        continue;
                    }
                    let seed2 = seed ^ (st.item as u32) ^ 10;
                    if self.sim.drops.len() < 64 {
                        self.sim.spawn_stack_drop(
                            x * BLOCK + BLOCK / 2,
                            y * BLOCK + BLOCK / 4,
                            z * BLOCK + BLOCK / 2,
                            st,
                            seed2,
                        );
                    }
                }
                self.save.chests.remove(i);
            }
        } else if k == FURNACE {
            if let Some(i) = self
                .save
                .furnaces
                .iter()
                .position(|f| f.x == x && f.y == y && f.z == z && f.dim == dim)
            {
                let inv = [
                    (self.save.furnaces[i].input, self.save.furnaces[i].input_n),
                    (self.save.furnaces[i].output, self.save.furnaces[i].output_n),
                ];
                for (it, n) in inv {
                    if it != AIR && n > 0 {
                        drop(it, n, 20 + it as u32);
                    }
                }
                self.save.furnaces.remove(i);
            }
        } else if bstate::is_sign(b) {
            self.save.signs.free_slot(bstate::sign_slot(b));
        } else if k == crate::RAIL {
            if let Some((item, vx, vy, vz)) =
                crate::vehicle::drop_cart_at_cell(&mut self.save, &mut self.riding, dim, x, y, z)
            {
                self.sim.spawn_drop(vx, vy, vz, item, 1, seed ^ 11);
            }
        }
        self.world.set(dim, x, y, z, AIR);
        let _ = self.record_edit(dim, x, y, z, AIR);
        self.sim.note_block(x, y, z, AIR);
        // A rail resting on the broken block pops off; rails that lost a
        // height neighbour reshape around the change.
        let support_rail = self.world.get(dim, x, y + 1, z);
        if bstate::is_rail(support_rail) {
            if let Some((item, vx, vy, vz)) =
                crate::vehicle::drop_cart_at_cell(&mut self.save, &mut self.riding, dim, x, y + 1, z)
            {
                self.sim.spawn_drop(vx, vy, vz, item, 1, seed ^ 12);
            }
            if harvest {
                let item = blocks::drop_of(support_rail);
                self.sim.spawn_drop(
                    x * BLOCK + BLOCK / 2,
                    (y + 1) * BLOCK + BLOCK / 4,
                    z * BLOCK + BLOCK / 2,
                    item,
                    1,
                    seed ^ 13,
                );
            }
            self.world.set(dim, x, y + 1, z, AIR);
            let _ = self.record_edit(dim, x, y + 1, z, AIR);
            self.sim.note_block(x, y + 1, z, AIR);
            self.settle_rails(dim, x, y + 1, z);
        }
        if k == crate::RAIL {
            self.settle_rails(dim, x, y, z);
        }
        // Foliage growing on the broken block pops off with it (tall grass,
        // flowers, saplings), matching PS1's blocks::settle.
        let above = self.world.get(dim, x, y + 1, z);
        let ak = kind_of(above);
        if matches!(
            ak,
            crate::TALL_GRASS | crate::FLOWER_R | crate::FLOWER_Y | crate::SAPLING
        ) {
            if ak == crate::TALL_GRASS {
                if seed % 8 == 0 {
                    self.sim.spawn_drop(
                        x * BLOCK + BLOCK / 2,
                        (y + 1) * BLOCK + BLOCK / 4,
                        z * BLOCK + BLOCK / 2,
                        crate::SEEDS,
                        1,
                        seed ^ 7,
                    );
                }
            } else if ak == crate::SAPLING {
                self.sim.spawn_drop(
                    x * BLOCK + BLOCK / 2,
                    (y + 1) * BLOCK + BLOCK / 4,
                    z * BLOCK + BLOCK / 2,
                    crate::SAPLING,
                    1,
                    seed ^ 8,
                );
            }
            self.world.set(dim, x, y + 1, z, AIR);
            let _ = self.record_edit(dim, x, y + 1, z, AIR);
            self.sim.note_block(x, y + 1, z, AIR);
        }
        self.sim.redstone.mark_dirty();
        {
            let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
            self.sim.wake_fluid(x + 1, y, z);
            self.sim.wake_fluid(x - 1, y, z);
            self.sim.wake_fluid(x, y + 1, z);
            self.sim.wake_fluid(x, y - 1, z);
            self.sim.wake_fluid(x, y, z + 1);
            self.sim.wake_fluid(x, y, z - 1);
        }
        // Tool wear and exhaustion.
        if !mode::creative() {
            self.save.player.exhaustion += EXH_BREAK;
            let class = blocks::tool_for(b);
            if class != TOOL_NONE && blocks::tool_tier(&self.save.player, class) > 0 {
                self.wear_tool(class, 1);
            }
        }
        self.save.player.hotbar_sync();
        self.audio.play(self.audio.break_snd());
    }

    fn use_or_place(&mut self) {
        // Mob interaction/feeding takes priority over the block behind it.
        let (dxq, dyq, dzq) = self.camera_forward_q12();
        let mob_target = crate::mob::ray_pick(
            self.save.player.x,
            self.save.player.y + EYE_HEIGHT,
            self.save.player.z,
            dxq,
            dyq,
            dzq,
            (4.5 * BLOCK as f32) as i32,
        );
        if self.in_use_edge() {
            if let Some(t) = mob_target {
                let item = self.held_item();
                let wheat = self.inv_count(crate::WHEAT_ITEM);
                match crate::mob::interact(t, item, wheat) {
                    crate::mob::Interact::Tamed => {
                        self.save.player.inv_take(crate::BONE);
                        self.save.player.hotbar_sync();
                        self.toast = "TAMED".into();
                        self.toast_t = 100;
                        self.audio.play(self.audio.confirm());
                        return;
                    }
                    crate::mob::Interact::Sat(sitting) => {
                        self.toast = if sitting { "SITTING".into() } else { "FOLLOWING".into() };
                        self.toast_t = 100;
                        self.audio.play(self.audio.confirm());
                        return;
                    }
                    crate::mob::Interact::Traded => {
                        for _ in 0..8 {
                            self.save.player.inv_take(crate::WHEAT_ITEM);
                        }
                        self.give_item(crate::IRON_ORE, 1);
                        self.save.player.hotbar_sync();
                        self.toast = "TRADED".into();
                        self.toast_t = 100;
                        self.audio.play(self.audio.confirm());
                        return;
                    }
                    crate::mob::Interact::None => {}
                }
                if item != AIR
                    && (self.inv_count(item) > 0 || mode::creative())
                    && crate::mob::feed(t, item)
                {
                    if !mode::creative() {
                        self.save.player.inv_take(item);
                        self.save.player.hotbar_sync();
                    }
                    self.audio.play(23);
                    return;
                }
            }
        }
        // Eat: hold use (right click / left trigger) while holding food. This
        // does not need a block target and never happens automatically.
        let food_item = self.held_item();
        if let Some((food, sat)) = food_values(food_item) {
            if self.eat_cool == 0
                && self.save.player.food < MAX_FOOD
                && self.inv_count(food_item) > 0
            {
                if !mode::creative() {
                    self.save.player.inv_take(food_item);
                }
                eat_player(&mut self.save.player, food, sat);
                self.save.player.hotbar_sync();
                self.audio.play(23);
                self.eat_cool = 12;
                self.dirty = true;
            }
            return;
        }
        let use_edge = self.in_use_edge();
        if use_edge {
            let dim = self.world.dim;
            if self.riding >= 0 {
                let save = &mut self.save;
                crate::vehicle::dismount(&save.vehicles, &mut save.player, &mut self.riding);
                self.sync_ride();
                self.audio.play(12);
                return;
            }
            let (pdx, pdy, pdz) = self.camera_forward_q12();
            let (px0, py0, pz0) = (
                self.save.player.x,
                self.save.player.y + EYE_HEIGHT,
                self.save.player.z,
            );
            let veh = crate::vehicle::ray_pick(
                &self.save.vehicles,
                dim,
                px0,
                py0,
                pz0,
                pdx,
                pdy,
                pdz,
                (4.5 * BLOCK as f32) as i32,
            )
            .or_else(|| {
                if self.pick.hit {
                    crate::vehicle::near_pick(&self.save.vehicles, &self.pick, dim)
                } else {
                    None
                }
            });
            if let Some(vi) = veh {
                crate::vehicle::mount(
                    &self.save.vehicles,
                    vi,
                    &mut self.save.player,
                    &mut self.riding,
                );
                self.sync_ride();
                self.audio.play(12);
                return;
            }
            let item = self.held_item();
            if self.pick.hit && (item == crate::BOAT || item == crate::MINECART) {
                if item == crate::BOAT {
                    let mut at = None;
                    if crate::is_water(self.world.get(dim, self.pick.bx, self.pick.by, self.pick.bz)) {
                        at = Some((self.pick.bx, self.pick.by, self.pick.bz));
                    } else if crate::is_water(self.world.get(dim, self.pick.px, self.pick.py, self.pick.pz)) {
                        at = Some((self.pick.px, self.pick.py, self.pick.pz));
                    }
                    if let Some((bx, by, bz)) = at {
                        if self.inv_count(item) > 0 || mode::creative() {
                            let pyaw = self.save.player.yaw;
                            if let Some(vi) = crate::vehicle::spawn_boat_at(
                                &mut self.save,
                                &self.world,
                                bx,
                                by,
                                bz,
                                pyaw,
                            ) {
                                if self.save.player.inv_take(item) {
                                    self.audio.play(22);
                                    self.place_cool = 4;
                                    return;
                                }
                                let _ = crate::vehicle::break_vehicle(&mut self.save.vehicles, &mut self.riding, vi);
                            }
                        }
                    }
                } else if bstate::is_rail(self.world.get(dim, self.pick.bx, self.pick.by, self.pick.bz)) {
                    if self.inv_count(item) > 0 || mode::creative() {
                        let pyaw = self.save.player.yaw;
                        if let Some(vi) = crate::vehicle::spawn_cart_at(
                            &mut self.save,
                            &self.world,
                            self.pick.bx,
                            self.pick.by,
                            self.pick.bz,
                            pyaw,
                        ) {
                            if self.save.player.inv_take(item) {
                                self.audio.play(self.audio.place_snd());
                                self.place_cool = 4;
                                return;
                            }
                            let _ = crate::vehicle::break_vehicle(&mut self.save.vehicles, &mut self.riding, vi);
                        }
                    }
                }
            }
        }
        if !self.pick.hit {
            return;
        }
        let pick = self.pick;
        let dim = self.world.dim;
        let hit_b = self.world.get(dim, pick.bx, pick.by, pick.bz);
        let k = kind_of(hit_b);
        // Interactions first.
        match k {
            crate::DOOR_C => {
                let open = !bstate::door_open(hit_b);
                let facing = bstate::door_facing(hit_b);
                let upper = bstate::door_upper(hit_b);
                let lower_y = if upper { pick.by - 1 } else { pick.by };
                let lb = self.world.get(dim, pick.bx, lower_y, pick.bz);
                let (of, oh) = if bstate::is_door(lb) {
                    (bstate::door_facing(lb), bstate::door_hinge(lb))
                } else {
                    (facing, bstate::door_hinge(hit_b))
                };
                let nl = bstate::door_hinged(false, of, open, oh);
                let nu = bstate::door_hinged(true, of, open, oh);
                self.world.set(dim, pick.bx, lower_y, pick.bz, nl);
                self.world.set(dim, pick.bx, lower_y + 1, pick.bz, nu);
                let _ = self.record_edit(dim, pick.bx, lower_y, pick.bz, nl);
                let _ = self.record_edit(dim, pick.bx, lower_y + 1, pick.bz, nu);
                self.audio.play(10);
                return;
            }
            crate::LEVER => {
                let on = !bstate::lever_on(hit_b);
                let nb = bstate::lever(bstate::mount_of(hit_b), on);
                let _ = self.record_set(pick.bx, pick.by, pick.bz, nb);
                {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    self.sim.lever_thrown(pick.bx, pick.by, pick.bz);
                }
                self.audio.play(12);
                return;
            }
            CHEST => {
                if let Some(idx) = self.find_or_add_chest(pick.bx, pick.by, pick.bz) {
                    self.inv.open_idx = idx;
                    self.inv.reset_cursor();
                    self.inv.clear_carry();
                    self.screen = Screen::Chest(idx);
                    self.audio.play(12);
                }
                return;
            }
            FURNACE => {
                if let Some(idx) = self.find_or_add_furnace(pick.bx, pick.by, pick.bz) {
                    self.inv.open_idx = idx;
                    self.inv.reset_cursor();
                    self.inv.clear_carry();
                    self.screen = Screen::Furnace(idx);
                    self.audio.play(12);
                }
                return;
            }
            CRAFT_TABLE => {
                self.open_inventory(true);
                return;
            }
            crate::BED => {
                let (rx, rz) = {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    crate::sleep::respawn_beside(pick.bx, pick.by, pick.bz)
                };
                self.save.respawn_bx = rx;
                self.save.respawn_bz = rz;
                let frac = (self.save.day % DAY_LEN) as f32 / DAY_LEN as f32;
                let thundering = self.sim.thundering();
                let night = (frac > 0.52 && frac < 0.98) || thundering;
                let monsters = if night {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    crate::sleep::monsters_near(pick.bx, pick.by, pick.bz)
                } else {
                    false
                };
                if !night {
                    self.toast = "RESPAWN POINT SET".into();
                } else if monsters {
                    self.toast = "NOT NOW, MONSTERS NEARBY".into();
                } else {
                    crate::sleep::begin();
                    self.toast = "RESPAWN POINT SET".into();
                }
                self.toast_t = 100;
                self.audio.play(self.audio.confirm());
                return;
            }
            crate::JUKEBOX => {
                self.jb_sel = self
                    .music
                    .jukebox_playing()
                    .map(|(_, t)| t as usize)
                    .unwrap_or(0)
                    .min(crate::musicdata::TRACKS.len().saturating_sub(1));
                self.music.jukebox_menu_open(&mut self.audio);
                self.screen = Screen::Jukebox;
                self.audio.play(self.audio.click());
                return;
            }
            crate::ENCHANT => {
                let lvl = xp_level(self.save.player.xp);
                let next = self.enchant_next();
                if lvl >= ENCHANT_LEVELS && next != 0 {
                    self.save.player.xp -= xp_total(lvl) - xp_total(lvl - ENCHANT_LEVELS);
                    match next {
                        1 => self.save.player.efficiency += 1,
                        2 => self.save.player.sharpness += 1,
                        _ => self.save.player.protection += 1,
                    }
                    crate::shim::spawn_particles(
                        pick.bx * BLOCK + BLOCK / 2,
                        pick.by * BLOCK + BLOCK,
                        pick.bz * BLOCK + BLOCK / 2,
                        (150, 110, 230),
                        12,
                        self.game_tick as u32,
                        18,
                    );
                    self.audio.play(self.audio.confirm());
                } else {
                    self.audio.play(self.audio.click());
                }
                return;
            }
            SIGN => {
                let slot = bstate::sign_slot(hit_b);
                self.open_sign_editor(slot);
                return;
            }
            _ => {}
        }
        // Place the selected item.
        let item = self.held_item();
        if item == AIR {
            return;
        }
        if mode::creative() {
            // Creative places without consuming.
        } else if self.inv_count(item) == 0 {
            self.save.player.hotbar_sync();
            return;
        }
        let (px, py, pz) = (pick.px, pick.py, pick.pz);
        if !blocks::replaceable(self.world.get(dim, px, py, pz)) {
            return;
        }
        // Seeds plant wheat on soil.
        if item == crate::SEEDS {
            let below = self.world.get(dim, px, py - 1, pz);
            if (below == crate::GRASS || below == crate::DIRT) && self.edit_ok(dim, px, py, pz) {
                let _ = self.record_set(px, py, pz, crate::WHEAT);
                {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    self.sim.plant_crop(px, py, pz);
                }
                if !mode::creative() {
                    self.save.player.inv_take(item);
                    self.save.player.hotbar_sync();
                }
                self.audio.play(self.audio.place_snd());
            }
            return;
        }
        if item == crate::SAPLING {
            let below = self.world.get(dim, px, py - 1, pz);
            if (below == crate::GRASS || below == crate::DIRT) && self.edit_ok(dim, px, py, pz) {
                let _ = self.record_set(px, py, pz, crate::SAPLING);
                {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    self.sim.plant_sapling(px, py, pz);
                }
                if !mode::creative() {
                    self.save.player.inv_take(item);
                    self.save.player.hotbar_sync();
                }
                self.audio.play(self.audio.place_snd());
            }
            return;
        }
        if item == crate::WATER_BUCKET || item == crate::LAVA_BUCKET {
            let fluid = if item == crate::WATER_BUCKET { crate::WATER } else { crate::LAVA };
            if self.edit_ok(dim, px, py, pz) {
                let _ = self.record_set(px, py, pz, fluid);
                if !mode::creative() {
                    self.save.player.inv_take(item);
                    self.give_item(crate::BUCKET, 1);
                    self.save.player.hotbar_sync();
                }
                self.audio.play(self.audio.place_snd());
            }
            return;
        }
        if item == crate::BUCKET {
            let tb = self.world.get(dim, pick.bx, pick.by, pick.bz);
            if crate::is_water(tb) || crate::is_lava(tb) {
                let filled = if crate::is_water(tb) {
                    crate::WATER_BUCKET
                } else {
                    crate::LAVA_BUCKET
                };
                let _ = self.record_set(pick.bx, pick.by, pick.bz, AIR);
                if !mode::creative() {
                    self.save.player.inv_take(item);
                    self.give_item(filled, 1);
                    self.save.player.hotbar_sync();
                }
                self.audio.play(self.audio.place_snd());
            }
            return;
        }
        if item == crate::FISHING_ROD {
            if self.fish_t == 0 && self.looks_at_water() {
                let r = (self.game_tick.wrapping_mul(2_654_435_761) >> 16) % 501;
                self.fish_t = crate::units::java_ticks(100 + r as i32) as u16;
                self.audio.play(22);
            }
            return;
        }
        if matches!(
            item,
            crate::POTION_AWKWARD
                | crate::POTION_SPEED
                | crate::POTION_STRENGTH
                | crate::POTION_REGEN
                | crate::POTION_FIRE
        ) {
            if self.inv_count(item) > 0 {
                if !mode::creative() {
                    self.save.player.inv_take(item);
                }
                match item {
                    crate::POTION_SPEED => self.save.player.eff_speed = POTION_TIME as i16,
                    crate::POTION_STRENGTH => self.save.player.eff_strength = POTION_TIME as i16,
                    crate::POTION_REGEN => self.save.player.eff_regen = POTION_REGEN_TIME as i16,
                    crate::POTION_FIRE => self.save.player.eff_fire = POTION_TIME as i16,
                    _ => {}
                }
                self.save.player.hotbar_sync();
                self.audio.play(23);
            }
            return;
        }
        if item == crate::FLINT_STEEL {
            let hit = self.world.get(dim, pick.bx, pick.by, pick.bz);
            let mut did;
            if hit == crate::TNT {
                let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                did = crate::tnt::prime(pick.bx, pick.by, pick.bz, crate::tnt::FUSE_FULL);
            } else {
                did = self.light_portal_frame(pick.px, pick.py, pick.pz, crate::PORTAL);
                if !did {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    did = self.sim.light_fire_at(pick.px, pick.py, pick.pz);
                }
            }
            if did {
                self.wear_item(crate::FLINT_STEEL);
                self.save.player.hotbar_sync();
                self.audio.play(self.audio.place_snd());
            }
            return;
        }
        if item == crate::BONEMEAL {
            if self.world.get(dim, pick.bx, pick.by, pick.bz) == crate::WHEAT
                && self.inv_count(crate::BONEMEAL) > 0
            {
                let grew = {
                    let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
                    self.sim.bone_meal(pick.bx, pick.by, pick.bz)
                };
                if grew {
                    if !mode::creative() {
                        self.save.player.inv_take(crate::BONEMEAL);
                    }
                    crate::shim::spawn_particles(
                        pick.bx * BLOCK + BLOCK / 2,
                        pick.by * BLOCK + BLOCK,
                        pick.bz * BLOCK + BLOCK / 2,
                        (220, 230, 180),
                        8,
                        self.game_tick as u32,
                        16,
                    );
                    self.save.player.hotbar_sync();
                    self.audio.play(self.audio.place_snd());
                }
            }
            return;
        }
        if item == crate::VOID_EYE {
            // Void portal frame lighting (matching the PS1 frame rule).
            if self.light_portal_frame(pick.px, pick.py, pick.pz, crate::VOID_PORTAL)
                && !mode::creative()
            {
                self.save.player.inv_take(crate::VOID_EYE);
                self.save.player.hotbar_sync();
                self.audio.play(self.audio.place_snd());
            }
            return;
        }
        // Things that are not placeable blocks/items do nothing.
        let non_place = matches!(
            item,
            crate::FLINT_STEEL
                | crate::VOID_EYE
                | crate::BOTTLE
                | crate::POTION_AWKWARD
                | crate::POTION_SPEED
                | crate::POTION_STRENGTH
                | crate::POTION_REGEN
                | crate::POTION_FIRE
                | crate::BONEMEAL
                | crate::BOW
                | crate::FISHING_ROD
                | crate::WHEAT_ITEM
                | crate::RAW_MEAT
                | crate::COOKED_MEAT
                | crate::BREAD
                | crate::RAW_FISH
                | crate::COAL_ORE
                | crate::IRON_ORE
                | crate::GOLD_ORE
                | crate::DIAMOND_ORE
                | crate::IRON_INGOT
                | crate::STICK
                | crate::STRING
                | crate::BONE
                | crate::GUNPOWDER
                | crate::ARROW
                | crate::CLAY
                | crate::SUGAR_CANE
                | crate::EMBER_CAP
                | crate::EMBER_ROD
                | crate::WAILER_TEAR
                | crate::MAGMA_PASTE
                | crate::VOID_PEARL
        ) || (item >= crate::ARMOR0 && item < crate::ARMOR0 + crate::ARMOR_KINDS)
            || inventory::is_tool_item(item);
        if non_place {
            return;
        }
        // Player body intersection check.
        if !matches!(
            item,
            crate::SEEDS | crate::WATER | crate::LAVA | crate::TORCH | crate::RSTORCH | crate::LEVER
        ) {
            let x0 = px * BLOCK;
            let z0 = pz * BLOCK;
            let y0 = py * BLOCK;
            let p = &self.save.player;
            let solid = shape_solid_for_place(item);
            if solid
                && p.x + PLAYER_HALF_W > x0
                && p.x - PLAYER_HALF_W < x0 + BLOCK
                && p.y + PLAYER_HEIGHT > y0
                && p.y < y0 + BLOCK
                && p.z + PLAYER_HALF_W > z0
                && p.z - PLAYER_HALF_W < z0 + BLOCK
            {
                return;
            }
        }
        let facing = bstate::facing_of_yaw(self.save.player.yaw);
        match item {
            crate::DOOR_C => {
                let below = self.world.get(dim, px, py - 1, pz);
                if !blocks::replaceable(self.world.get(dim, px, py + 1, pz))
                    || blocks::replaceable(below)
                    || self.world.get(dim, px, py + 1, pz) != AIR
                {
                    return;
                }
                if !self.edit_ok(dim, px, py, pz) || !self.edit_ok(dim, px, py + 1, pz) {
                    return;
                }
                let plan = self.double_door_plan_at(dim, px, py, pz, facing);
                let df = plan & 3;
                let hinge = plan & 4 != 0;
                let _ = self.record_set(px, py, pz, bstate::door_hinged(false, df, false, hinge));
                let _ = self.record_set(px, py + 1, pz, bstate::door_hinged(true, df, false, hinge));
                self.mirror_double_door_partner(dim, px, py, pz, df, hinge);
            }
            crate::BED => {
                let (hx, hz) = (
                    px + bstate::FDX[facing as usize],
                    pz + bstate::FDZ[facing as usize],
                );
                if !blocks::replaceable(self.world.get(dim, hx, py, hz)) {
                    return;
                }
                if !self.edit_ok(dim, px, py, pz) || !self.edit_ok(dim, hx, py, hz) {
                    return;
                }
                let _ = self.record_set(px, py, pz, bstate::bed(false, facing));
                let _ = self.record_set(hx, py, hz, bstate::bed(true, facing));
            }
            crate::TORCH | crate::RSTORCH | crate::LEVER => {
                let (nx, ny, nz) = (pick.nx, pick.ny, pick.nz);
                let hit = self.world.get(dim, pick.bx, pick.by, pick.bz);
                if !blocks::replaceable(hit) && !is_sturdy(hit) {
                    return;
                }
                let mount = if ny == 1 {
                    0
                } else if ny == 0 {
                    match bstate::facing_of_step(nx, nz) {
                        Some(f) => 1 + f,
                        None => return,
                    }
                } else {
                    return;
                };
                let b = match item {
                    crate::LEVER => bstate::lever(mount, false),
                    _ => bstate::make(item, mount),
                };
                let _ = self.record_set(px, py, pz, b);
            }
            crate::LADDER => {
                if pick.ny != 0 {
                    return;
                }
                let Some(f) = bstate::facing_of_step(pick.nx, pick.nz) else {
                    return;
                };
                let _ = self.record_set(px, py, pz, bstate::make(crate::LADDER, f));
            }
            crate::SIGN => {
                let Some(slot) = self.save.signs.alloc() else {
                    self.toast = "MAX SIGNS".into();
                    self.toast_t = 100;
                    return;
                };
                let _ = self.record_set(px, py, pz, bstate::sign(slot));
                if !mode::creative() {
                    self.save.player.inv_take(item);
                    self.save.player.hotbar_sync();
                }
                self.open_sign_editor(slot);
                self.audio.play(self.audio.place_snd());
                return;
            }
            CHEST => {
                if self.save.chests.len() >= crate::MAX_CHESTS {
                    self.toast = "TOO MANY CHESTS".into();
                    self.toast_t = 100;
                    return;
                }
                let _ = self.record_set(px, py, pz, CHEST);
                self.save.chests.push(Chest {
                    x: px,
                    y: py,
                    z: pz,
                    dim,
                    slots: [ItemStack::EMPTY; inventory::CHEST_SLOTS],
                });
            }
            FURNACE => {
                if self.save.furnaces.len() >= crate::MAX_FURNACES {
                    self.toast = "TOO MANY FURNACES".into();
                    self.toast_t = 100;
                    return;
                }
                let _ = self.record_set(px, py, pz, FURNACE);
                self.save.furnaces.push(Furnace {
                    x: px,
                    y: py,
                    z: pz,
                    dim,
                    ..Furnace::blank()
                });
            }
            crate::STAIRS_N => {
                let _ = self.record_set(px, py, pz, blocks::stairs_for_yaw(self.save.player.yaw));
            }
            crate::PISTON => {
                let sp = sin_q12((self.save.player.pitch as i32 & 0x0FFF) as u16);
                let look = if sp > 2896 {
                    2
                } else if sp < -2896 {
                    3
                } else {
                    [4u8, 0, 5, 1][facing as usize]
                };
                let _ = self.record_set(px, py, pz, bstate::piston(look ^ 1, false));
            }
            crate::RAIL => {
                if !blocks::is_sturdy(self.world.get(dim, px, py - 1, pz)) {
                    return;
                }
                let st = crate::vehicle::rail_desired_state(&self.world, dim, px, py, pz, 0);
                if !self.record_set(px, py, pz, bstate::rail(st)) {
                    return;
                }
                self.settle_rails(dim, px, py, pz);
            }
            _ => {
                if !self.record_set(px, py, pz, item) {
                    return;
                }
            }
        }
        if !mode::creative() {
            self.save.player.inv_take(item);
            self.save.player.hotbar_sync();
        }
        self.audio.play(self.audio.place_snd());
    }

    fn open_sign_editor(&mut self, slot: u8) {
        self.sign_buf = [b' '; 64];
        self.sign_len = 0;
        self.sign_row = 0;
        self.sign_col = 0;
        if let Some(t) = self.save.signs.get(slot) {
            let n = t.len().min(64);
            self.sign_buf[..n].copy_from_slice(&t[..n]);
            self.sign_len = n;
        }
        self.screen = Screen::SignEdit { slot };
    }

    fn find_or_add_chest(&mut self, x: i32, y: i32, z: i32) -> Option<usize> {
        let dim = self.world.dim;
        if let Some(i) = self
            .save
            .chests
            .iter()
            .position(|c| c.x == x && c.y == y && c.z == z && c.dim == dim)
        {
            return Some(i);
        }
        if self.save.chests.len() >= crate::MAX_CHESTS {
            return None;
        }
        self.save.chests.push(Chest {
            x,
            y,
            z,
            dim,
            slots: [ItemStack::EMPTY; inventory::CHEST_SLOTS],
        });
        Some(self.save.chests.len() - 1)
    }

    fn find_or_add_furnace(&mut self, x: i32, y: i32, z: i32) -> Option<usize> {
        let dim = self.world.dim;
        if let Some(i) = self
            .save
            .furnaces
            .iter()
            .position(|f| f.x == x && f.y == y && f.z == z && f.dim == dim)
        {
            return Some(i);
        }
        if self.save.furnaces.len() >= crate::MAX_FURNACES {
            return None;
        }
        self.save.furnaces.push(Furnace {
            x,
            y,
            z,
            dim,
            ..Furnace::blank()
        });
        Some(self.save.furnaces.len() - 1)
    }

    fn tick_furnaces(&mut self) {
        // 200 game ticks = 600 sim ticks per item.
        const SMELT_TICKS: u16 = 600;
        for f in &mut self.save.furnaces {
            if f.input_n == 0 || f.input == AIR {
                f.progress = 0;
                continue;
            }
            let result = furnace_smelt_result(f.input);
            if result == AIR || (f.output_n > 0 && f.output != result) || f.output_n >= 64 {
                f.progress = 0;
                continue;
            }
            if f.progress == 0 {
                if f.fuel >= 2 {
                    f.fuel -= 2;
                } else {
                    continue;
                }
            }
            f.progress += 1;
            if f.progress >= SMELT_TICKS {
                f.progress = 0;
                f.input_n -= 1;
                if f.input_n == 0 {
                    f.input = AIR;
                }
                f.output = result;
                f.output_n += 1;
                self.dirty = true;
            }
        }
    }

    fn reset_world_systems(&mut self, new_world: bool) {
        crate::bow::reset();
        crate::sleep::cancel();
        crate::shim::clear_queues();
        self.sim.reset();
        let (px, pz) = (self.save.player.x, self.save.player.z);
        let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
        crate::mob::reset_session();
        crate::tnt::reset_session();
        if new_world {
            self.save.dragon_slain = false;
            crate::mob::settle_dragon(false, px, pz);
            crate::mob::populate(px, pz);
        } else {
            crate::mob::set_dragon_slain(self.save.dragon_slain);
            let mut parked = [crate::mob::NO_PARKED; crate::TAMED_CAP];
            let n = self.save.n_wolves.min(crate::TAMED_CAP);
            for i in 0..n {
                let w = self.save.wolves[i];
                parked[i] = crate::mob::Parked {
                    used: true,
                    dim: w.dim,
                    x: w.x,
                    y: w.y,
                    z: w.z,
                    hp: w.hp,
                    sit: w.sit,
                };
            }
            crate::mob::set_tamed(&parked[..n]);
            self.sim.weather_restore(
                self.save.weather_flags,
                self.save.rain_t,
                self.save.thunder_t,
                self.save.clear_t,
            );
            self.sim.regrow_from_edits(&self.save);
            self.sim.note_load_edits(&self.save);
            crate::mob::settle_dragon(self.world.dim == crate::world::DIM_VOID, px, pz);
        }
    }

    fn drain_sounds(&mut self) {
        for idx in crate::shim::take_sounds() {
            self.audio.play(idx);
        }
    }

    fn melee_damage(&self) -> i16 {
        let p = &self.save.player;
        let (class, tier_u8) = p.held_tool();
        let class = if matches!(
            class,
            crate::TOOL_SWORD | crate::TOOL_AXE | TOOL_PICK | crate::TOOL_SHOVEL
        ) {
            class
        } else {
            TOOL_NONE
        };
        let tier = tier_u8 as i32;
        let base = match class {
            crate::TOOL_SWORD => 4 + tier - 1,
            crate::TOOL_AXE => 7 + tier - 1,
            TOOL_PICK => 2 + tier - 1,
            crate::TOOL_SHOVEL => 2 + tier - 1,
            _ => 1,
        };
        let base = base.max(1) + if p.eff_strength > 0 { 3 } else { 0 };
        let charge = ((2 * p.attack_t as i32 + 3) * 256 / 24).min(256);
        let mut d100 = base * 100 * (5120 + 20480 * charge * charge / 65536) / 25600;
        let falling = !p.on_ground && p.vy < 0 && !p.fly;
        if falling && charge >= 230 {
            d100 = d100 * 3 / 2 / 100 * 100;
        }
        if p.sharpness > 0 {
            let sharp = 50 * p.sharpness as i32 + 50;
            d100 += sharp * (51 + 205 * charge / 256) / 256;
        }
        ((d100 + 50) / 100).max(0) as i16
    }

    fn wear_item(&mut self, item: u8) {
        if mode::creative() || self.held_item() != item {
            return;
        }
        let max = inventory::item_max_durability(item);
        if max == 0 {
            return;
        }
        let mut st = self.save.player.held_stack();
        if st.durability == 0 || st.durability > max {
            st.durability = max;
        }
        let before = st.durability;
        st.durability = st.durability.saturating_sub(1);
        if st.durability == 0 {
            *self.save.player.stock.selected_stack_mut() = ItemStack::EMPTY;
            self.toast = "ITEM BROKE".into();
            self.toast_t = 100;
            self.audio.play(7);
        } else {
            *self.save.player.stock.selected_stack_mut() = st;
            if before > 2 && st.durability <= 2 {
                self.toast = "ITEM ALMOST BROKEN".into();
                self.toast_t = 100;
            }
        }
        self.save.player.hotbar_sync();
    }

    fn wear_tool(&mut self, class: u8, uses: u16) {
        if mode::creative() || class == TOOL_NONE {
            return;
        }
        let (c, _) = self.held_tool();
        if c != class {
            return;
        }
        let max = inventory::item_max_durability(self.held_item());
        if max == 0 {
            return;
        }
        let mut st = self.save.player.held_stack();
        if st.durability == 0 || st.durability > max {
            st.durability = max;
        }
        let before = st.durability;
        let broke = st.damage(uses);
        *self.save.player.stock.selected_stack_mut() = if broke {
            ItemStack::EMPTY
        } else {
            st
        };
        if broke {
            self.toast = "TOOL BROKE".into();
            self.toast_t = 100;
            self.audio.play(7);
        } else {
            let warn = (max / 10).max(4);
            if before > warn && st.durability <= warn {
                self.toast = "TOOL ALMOST BROKEN".into();
                self.toast_t = 100;
            }
        }
        self.save.player.hotbar_sync();
    }

    fn update_survival(&mut self, sprint: bool, move_dist: f32) {
        if mode::creative() {
            let p = &mut self.save.player;
            p.health = MAX_HEALTH;
            p.food = MAX_FOOD;
            p.air = MAX_AIR;
            p.burn = 0;
            p.hurt_cd = 0;
            p.hazard_t = 0;
            p.exhaustion = 0;
            p.saturation = SPAWN_SATURATION;
            return;
        }
        let p = &self.save.player;
        if p.y < 0 {
            self.save.player.health = 0;
            return;
        }
        let dim = self.world.dim;
        let bx = crate::world_to_block_x(p.x);
        let bz = crate::world_to_block_z(p.z);
        let feet = self.world.get(dim, bx, crate::world_to_block_y(p.y + 8), bz);
        let mid = self.world.get(dim, bx, crate::world_to_block_y(p.y + PLAYER_HEIGHT / 2), bz);
        let head = self.world.get(dim, bx, crate::world_to_block_y(p.y + EYE_HEIGHT), bz);
        let cactus = {
            let fy = crate::world_to_block_y(p.y + 8);
            let my = crate::world_to_block_y(p.y + PLAYER_HEIGHT / 2);
            let dirs = [(1, 0), (-1, 0), (0, 1), (0, -1)];
            let mut hit = false;
            for (dx, dz) in dirs {
                if self.world.get(dim, bx + dx, fy, bz + dz) == crate::CACTUS
                    || self.world.get(dim, bx + dx, my, bz + dz) == crate::CACTUS
                {
                    hit = true;
                }
            }
            hit
        };
        let open_sky = {
            let mut y = crate::world_to_block_y(p.y + PLAYER_HEIGHT);
            let mut open = true;
            while y < crate::terrain::CH {
                let b = self.world.get(dim, bx, y, bz);
                if b != AIR && !blocks::is_cross_plant(b) {
                    open = false;
                    break;
                }
                y += 1;
            }
            open
        };
        let rain_on = self.sim.raining()
            && crate::world::precipitation(bx, bz) == crate::world::PRECIP_RAIN
            && open_sky;
        let p = &mut self.save.player;
        if p.hurt_cd > 0 {
            p.hurt_cd -= 1;
        }
        if p.hazard_t > 0 {
            p.hazard_t -= 1;
        }
        let mut hurt = 0;
        let mut cd = HAZARD_FAST_CD;
        let mut fiery = false;
        let mut armoured = false;
        if crate::is_lava(feet) || crate::is_lava(mid) {
            hurt = 4;
            cd = HAZARD_FAST_CD;
            p.burn = FIRE_DURATION;
            fiery = true;
            armoured = true;
        } else if feet == crate::FIRE || mid == crate::FIRE {
            hurt = 1;
            cd = HAZARD_FAST_CD;
            p.burn = p.burn.max(FIRE_BLOCK_BURN);
            fiery = true;
            armoured = true;
        }
        if hurt == 0 && cactus {
            hurt = 1;
            cd = HAZARD_FAST_CD;
            armoured = true;
        }
        if crate::is_water(head) {
            if p.air > 0 {
                p.air -= 1;
                if p.air == 0 {
                    p.hazard_t = p.hazard_t.max(HAZARD_SLOW_CD);
                }
            } else if hurt < 2 {
                hurt = 2;
                cd = HAZARD_SLOW_CD;
                armoured = false;
            }
            p.burn = 0;
        } else {
            p.air = MAX_AIR;
            if p.burn > 0 && rain_on {
                p.burn = 0;
            }
        }
        if p.eff_speed > 0 { p.eff_speed -= 1; }
        if p.eff_strength > 0 { p.eff_strength -= 1; }
        if p.eff_regen > 0 { p.eff_regen -= 1; }
        if p.eff_fire > 0 {
            p.eff_fire -= 1;
            p.burn = 0;
            if fiery { hurt = 0; }
        }
        if p.burn > 0 {
            p.burn -= 1;
            if hurt == 0 {
                hurt = 1;
                cd = HAZARD_SLOW_CD;
                armoured = false;
            }
        }
        let mut taken = 0;
        if hurt > 0 && p.hazard_t == 0 {
            p.hazard_t = cd;
            taken = take_hit_player(p, hurt, armoured);
        }
        if taken > 0 {
            self.hurt_flash = 12;
            self.audio.play(9);
            crate::sleep::cancel();
        }
        // Exhaustion -> saturation / hunger.
        if sprint && move_dist > 0.1 {
            p.exhaustion += (move_dist * 100.0) as i32;
        }
        if p.exhaustion >= 4 * EXH_POINT {
            p.exhaustion -= 4 * EXH_POINT;
            if p.saturation > 0 {
                p.saturation = (p.saturation - 100).max(0);
            } else if p.food > 0 {
                p.food -= 1;
            }
        }
        if p.eff_regen > 0 && p.health < MAX_HEALTH && p.eff_regen % REGEN_POTION_PERIOD as i16 == 0 {
            p.health += 1;
        }
        let hurt_now = p.health < MAX_HEALTH;
        if p.food >= MAX_FOOD && p.saturation > 0 && hurt_now {
            p.regen_tick += 1;
            if p.regen_tick as i32 >= REGEN_FAST {
                let f = p.saturation.min(600);
                p.heal_frac += f / 6;
                if p.heal_frac >= 100 {
                    p.heal_frac -= 100;
                    p.health += 1;
                }
                p.exhaustion += f * EXH_POINT / 100;
                p.regen_tick = 0;
            }
        } else if p.food >= 18 && hurt_now {
            p.regen_tick += 1;
            if p.regen_tick as i32 >= REGEN_PERIOD {
                p.health += 1;
                p.exhaustion += EXH_REGEN;
                p.regen_tick = 0;
            }
        } else if p.food == 0 {
            p.regen_tick += 1;
            if p.regen_tick as i32 >= REGEN_PERIOD {
                if p.health > 1 {
                    p.health -= 1;
                }
                p.regen_tick = 0;
            }
        } else {
            p.regen_tick = 0;
        }
        p.hotbar_sync();
    }

    fn travel_to(&mut self, to: u8) {
        if to == self.world.dim {
            return;
        }
        let here = self.world.dim;
        let bx = crate::world_to_block_x(self.save.player.x);
        let bz = crate::world_to_block_z(self.save.player.z);
        // Auto-protect the portal's chunk in the dimension being left; the
        // arrival portal's chunk is protected in build_return_portal. The
        // player can clear either flag from RESET CHUNK (Triangle).
        let _ = self.save.edits.set_protected(here, bx >> 4, bz >> 4, true);
        let (nx, nz) = if to == crate::world::DIM_VOID {
            (0, 0)
        } else if to == crate::world::DIM_INFERNO {
            (bx / 8, bz / 8)
        } else if here == crate::world::DIM_VOID {
            (bx, bz)
        } else {
            (bx * 8, bz * 8)
        };
        {
            let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
            crate::mob::leave_dimension();
        }
        crate::shim::clear_queues();
        self.save.dim = to;
        self.world.clear(self.save.seed, to);
        self.world.ensure_ring_order(nx, nz, &self.save.edits, 2);
        let sy = self.world.surface_y(to, nx, nz);
        self.build_return_portal(to, nx, sy, nz);
        let (px, pz) = (nx * BLOCK + BLOCK / 2, nz * BLOCK + BLOCK / 2);
        {
            let p = &mut self.save.player;
            p.x = px;
            p.z = pz;
            p.y = sy * BLOCK;
            p.vy = 0;
            p.fall_peak = p.y;
        }
        self.unstuck_player();
        self.reset_runtime_pos();
        self.sprint_latched = false;
        self.sneak_latched = false;
        self.sim.portal_dwell = 0;
        self.sim.portal_immune = 1;
        {
            let _ctx = crate::shim::enter(&mut self.world, &mut self.save);
            crate::mob::leave_dimension();
            crate::mob::settle_dragon(to == crate::world::DIM_VOID, px, pz);
            crate::shim::clear_queues();
        }
        self.toast = match to {
            crate::world::DIM_INFERNO => "ENTERED THE INFERNO".into(),
            crate::world::DIM_VOID => "ENTERED THE VOID".into(),
            _ => "RETURNED TO THE OVERWORLD".into(),
        };
        self.toast_t = 140;
        self.audio.play(13);
    }

    fn build_return_portal(&mut self, dim: u8, bx: i32, by: i32, bz: i32) {
        let mut put = |x: i32, y: i32, z: i32, b: u8, always: bool| {
            if always || self.world.get(dim, x, y, z) != b {
                self.world.set(dim, x, y, z, b);
                let _ = self.record_edit(dim, x, y, z, b);
            }
        };
        for dx in -2..=3 {
            for dz in -2..=2 {
                put(bx + dx, by - 1, bz + dz, crate::OBSIDIAN, false);
                let walk_in = (0..=1).contains(&dx) && dz != 0;
                for h in 0..4 {
                    put(bx + dx, by + h, bz + dz, AIR, walk_in && h < 3);
                }
            }
        }
        for w in -1..=2 {
            put(bx + w, by + 3, bz, crate::OBSIDIAN, false);
        }
        for h in 0..3 {
            put(bx - 1, by + h, bz, crate::OBSIDIAN, false);
            put(bx + 2, by + h, bz, crate::OBSIDIAN, false);
            put(bx, by + h, bz, crate::PORTAL, false);
            put(bx + 1, by + h, bz, crate::PORTAL, false);
        }
        // Protect the chunk the arrival portal starts in by default.
        let _ = self.save.edits.set_protected(dim, bx >> 4, bz >> 4, true);
    }

    fn key_jukebox(&mut self, sc: i32) {
        let n = crate::musicdata::TRACKS.len().max(1);
        match sc {
            SC_UP | SC_W => {
                self.jb_sel = (self.jb_sel + n - 1) % n;
                self.audio.play(self.audio.click());
            }
            SC_DOWN | SC_S => {
                self.jb_sel = (self.jb_sel + 1) % n;
                self.audio.play(self.audio.click());
            }
            SC_LEFT | SC_A | SC_RIGHT | SC_D => {
                let m = self.music.jukebox_mode();
                let nm = if sc == SC_LEFT || sc == SC_A {
                    if m == 0 { 2 } else { m - 1 }
                } else {
                    (m + 1) % 3
                };
                self.music.jukebox_set_mode(nm);
                self.audio.play(self.audio.click());
            }
            SC_RETURN | SC_SPACE => {
                let mode = self.music.jukebox_mode();
                if self
                    .music
                    .jukebox_play(&mut self.audio, self.jb_sel as u8, mode)
                {
                    if self.demo.recording() {
                        let fr = self.demo.frames();
                        self.demo.record_audio(
                            fr,
                            crate::demo_run::AUDIO_PLAY,
                            self.jb_sel as u8,
                            mode,
                        );
                    }
                    self.audio.play(self.audio.confirm());
                } else {
                    self.audio.play(self.audio.click());
                }
            }
            SC_Q => {
                let now = self.music_clock;
                if self.demo.recording() {
                    let fr = self.demo.frames();
                    self.demo
                        .record_audio(fr, crate::demo_run::AUDIO_STOP, 0, 0);
                }
                self.music.jukebox_stop(&mut self.audio, now);
                self.audio.play(self.audio.click());
            }
            SC_ESCAPE => {
                let now = self.music_clock;
                self.music.jukebox_menu_close(&mut self.audio, now);
                self.audio.play(self.audio.click());
                self.screen = Screen::World;
            }
            _ => {}
        }
    }

    fn draw_jukebox(&mut self, fb: &mut Fb) {
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.6);
        let px = 36;
        let py = 16;
        let pw = 248;
        let ph = 208;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        fb.text(px + 10, py + 8, "JUKEBOX", (0x20, 0x20, 0x30), 2);
        let mode = match self.music.jukebox_mode() {
            crate::music::MODE_LOOP => "LOOP",
            crate::music::MODE_ALL => "ALL",
            _ => "ONCE",
        };
        fb.text_plain(px + 150, py + 12, &format!("MODE: {mode}"), (0x30, 0x30, 0x40), 1);
        if !self.music.available() {
            fb.text_centered(py + 96, "SOUNDTRACK FILES NOT FOUND", (0x60, 0x20, 0x20), 1);
        } else {
            let tracks = &crate::musicdata::TRACKS;
            for (i, t) in tracks.iter().enumerate() {
                let y = py + 32 + i as i32 * 13;
                let sel = i == self.jb_sel;
                if sel {
                    fb.fill_rect(px + 8, y - 2, pw - 16, 13, render::rgb(0x55, 0x66, 0x99));
                }
                let c = if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) };
                fb.text_plain(px + 14, y, t.name, c, 1);
            }
        }
        let status = match self.music.jukebox_playing() {
            Some((_, t)) => {
                let name = crate::musicdata::TRACKS
                    .get(t as usize)
                    .map(|x| x.name)
                    .unwrap_or("?");
                format!("NOW PLAYING: {name}")
            }
            None => "STOPPED".to_string(),
        };
        fb.text_plain(px + 10, py + ph - 42, &status, (0x30, 0x50, 0x30), 1);
        fb.text_plain(
            px + 10,
            py + ph - 28,
            "W/S: TRACK   A/D: MODE   ENTER: PLAY   Q: STOP",
            (0x28, 0x28, 0x30),
            1,
        );
        fb.text_plain(px + 10, py + ph - 16, "ESC: CLOSE", (0x28, 0x28, 0x30), 1);
    }

    fn inv_take_off_armor_slot(&mut self, slot: usize) -> bool {
        if slot >= inventory::ARMOR_SLOTS {
            return false;
        }
        let st = self.save.player.stock.armor[slot];
        if st.is_empty() {
            return false;
        }
        self.save.player.stock.armor[slot] = ItemStack::EMPTY;
        let left = self.save.player.stock.add_stack(st);
        if !left.is_empty() {
            self.drop_stack_at_player(left, st.item as u32 ^ slot as u32);
        }
        self.save.player.hotbar_sync();
        self.dirty = true;
        true
    }

    fn equip_best_armor(&mut self) -> bool {
        let mut changed = false;
        for slot in 0..inventory::ARMOR_SLOTS {
            let cur_tier = crate::armor_piece(self.save.player.stock.armor[slot].item)
                .map(|(t, _)| t);
            let mut best_idx: Option<usize> = None;
            let mut best_tier: Option<usize> = None;
            for idx in 0..inventory::INV_SLOTS {
                let st = self.save.player.stock.slots[idx];
                if st.is_empty() {
                    continue;
                }
                if let Some((t, s)) = crate::armor_piece(st.item) {
                    if s == slot && cur_tier.map_or(true, |c| t > c) {
                        if best_tier.map_or(true, |bt| t > bt) {
                            best_tier = Some(t);
                            best_idx = Some(idx);
                        }
                    }
                }
            }
            if let Some(idx) = best_idx {
                let st = self.save.player.stock.slots[idx];
                let old = self.save.player.stock.armor[slot];
                self.save.player.stock.slots[idx] = old;
                self.save.player.stock.armor[slot] = st;
                changed = true;
            }
        }
        if changed {
            self.save.player.hotbar_sync();
            self.dirty = true;
        }
        changed
    }

    fn take_off_armor(&mut self) -> bool {
        let mut changed = false;
        for slot in 0..inventory::ARMOR_SLOTS {
            if self.inv_take_off_armor_slot(slot) {
                changed = true;
            }
        }
        changed
    }

    fn cycle_weapon(&mut self) {
        let cur = self.save.player.stock.selected as usize;
        for step in 1..=inventory::HOTBAR_SLOTS {
            let j = (cur + step) % inventory::HOTBAR_SLOTS;
            let st = self.save.player.stock.slots[j];
            if inventory::is_tool_item(st.item) {
                self.save.player.stock.set_selected(j);
                self.save.player.hotbar_sync();
                let (c, t) = self.held_tool();
                self.toast = format!("TOOL: {} T{}", blocks::block_name(st.item), t.max(c));
                self.toast_t = 90;
                return;
            }
        }
        self.toast = "NO TOOLS IN HOTBAR".into();
        self.toast_t = 90;
    }

    /// Swap the selected hotbar stack with the off-hand stack (no sound; the
    /// caller decides feedback).
    fn swap_hand_stacks(&mut self) {
        let cur = self.save.player.stock.selected as usize;
        let held = self.save.player.stock.slots[cur];
        let off = self.save.player.stock.offhand;
        self.save.player.stock.slots[cur] = off;
        self.save.player.stock.offhand = held;
        self.save.player.hotbar_sync();
        self.dirty = true;
    }

    fn swap_offhand(&mut self) {
        let had = !self.save.player.stock.offhand.is_empty()
            || !self.save.player.held_stack().is_empty();
        if !had {
            return;
        }
        self.swap_hand_stacks();
        let cur = self.save.player.stock.offhand;
        if !cur.is_empty() && self.save.player.held_stack().item != cur.item {
            self.toast = format!("OFFHAND: {}", blocks::block_name(cur.item));
            self.toast_t = 90;
        } else if cur.is_empty() {
            self.toast = "OFFHAND CLEARED".into();
            self.toast_t = 90;
        }
        self.save.player.attack_t = 0;
    }

    /// Hold a placeable off-hand item in the main hand for one use when the
    /// main hand is empty or a tool (PS1 off-hand torch/block fallback).
    fn maybe_swap_offhand_for_place(&mut self) -> bool {
        let main = self.save.player.held_item();
        let off = self.save.player.stock.offhand;
        if !off.is_empty()
            && blocks::in_placeable(off.item)
            && (main == AIR || inventory::is_tool_item(main))
        {
            self.swap_hand_stacks();
            true
        } else {
            false
        }
    }

    fn camera_forward_q12(&self) -> (i32, i32, i32) {
        let p = &self.save.player;
        let (sy, cy) = (sin_q12(p.yaw), cos_q12(p.yaw));
        let pitch = p.pitch as u16;
        let (sp, cp) = (sin_q12(pitch), cos_q12(pitch));
        ((sy * cp) >> 12, sp, (cy * cp) >> 12)
    }

    fn looks_at_water(&self) -> bool {
        let (fx, fy, fz) = self.camera_forward_q12();
        let p = &self.save.player;
        let dim = self.world.dim;
        for d in 1..=4i32 {
            let wx = p.x + (fx * d * BLOCK) / 4096;
            let wy = p.y + EYE_HEIGHT + (fy * d * BLOCK) / 4096;
            let wz = p.z + (fz * d * BLOCK) / 4096;
            let b = self.world.get(
                dim,
                crate::world_to_block_x(wx),
                crate::world_to_block_y(wy),
                crate::world_to_block_z(wz),
            );
            if crate::is_water(b) {
                return true;
            }
        }
        false
    }

    fn enchant_next(&self) -> u8 {
        let p = &self.save.player;
        let (e, s, pr) = (p.efficiency, p.sharpness, p.protection);
        if e <= s && e <= pr && e < MAX_EFFICIENCY {
            1
        } else if s <= pr && s < MAX_EFFICIENCY {
            2
        } else if pr < MAX_EFFICIENCY {
            3
        } else {
            0
        }
    }

    fn light_portal_frame(&mut self, px: i32, py: i32, pz: i32, portal: u8) -> bool {
        let dim = self.world.dim;
        let obs = crate::OBSIDIAN;
        for along_z in [false, true] {
            let (dx, dz) = if along_z { (0i32, 1i32) } else { (1i32, 0i32) };
            for a in 0..2i32 {
                for h in 0..3i32 {
                    let ix0 = if along_z { px } else { px - a };
                    let iz0 = if along_z { pz - a } else { pz };
                    let y0 = py - h;
                    let mut ok = true;
                    for w in 0..2i32 {
                        for hh in 0..3i32 {
                            let b = self.world.get(dim, ix0 + w * dx, y0 + hh, iz0 + w * dz);
                            if !(b == AIR
                                || b == portal
                                || b == crate::PORTAL
                                || b == crate::VOID_PORTAL
                                || blocks::replaceable(b))
                            {
                                ok = false;
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    for k in -1..=2i32 {
                        if self.world.get(dim, ix0 + k * dx, y0 - 1, iz0 + k * dz) != obs
                            || self.world.get(dim, ix0 + k * dx, y0 + 3, iz0 + k * dz) != obs
                        {
                            ok = false;
                        }
                    }
                    for hh in 0..3i32 {
                        if self.world.get(dim, ix0 - dx, y0 + hh, iz0 - dz) != obs
                            || self.world.get(dim, ix0 + 2 * dx, y0 + hh, iz0 + 2 * dz) != obs
                        {
                            ok = false;
                        }
                    }
                    if !ok {
                        continue;
                    }
                    for w in 0..2i32 {
                        for hh in 0..3i32 {
                            let _ = self.record_set(ix0 + w * dx, y0 + hh, iz0 + w * dz, portal);
                        }
                    }
                    return true;
                }
            }
        }
        false
    }

}

fn food_values(item: u8) -> Option<(i32, i32)> {
    match item {
        crate::COOKED_MEAT => Some((8, 1280)),
        crate::BREAD => Some((5, 600)),
        crate::RAW_MEAT => Some((3, 180)),
        crate::RAW_FISH => Some((2, 40)),
        _ => None,
    }
}

fn eat_player(p: &mut Player, food: i32, sat: i32) {
    p.food = (p.food + food).min(MAX_FOOD);
    p.saturation = (p.saturation + sat).min(p.food * 100);
}

fn armored(raw: i32, p: &Player) -> i32 {
    if raw <= 0 {
        return 0;
    }
    let (points, tough) = armor_points(p);
    let protection = p.protection.min(MAX_EFFICIENCY) as i32;
    let r = (points * 20)
        .max(points * 100 - 400 * raw / (tough + 8))
        .min(2000);
    let after_armor = (raw * (2500 - r) + 1250) / 2500;
    (after_armor * (100 - protection * 12) / 100).max(1)
}

fn wear_armor_player(p: &mut Player, raw: i32) {
    if raw <= 0 || mode::creative() {
        return;
    }
    let loss = (raw / 4).max(1) as u16;
    for k in 0..inventory::ARMOR_SLOTS {
        let st = p.stock.armor[k];
        if !st.is_empty() && st.durability > 0 {
            let mut s = st;
            if s.damage(loss) {
                p.stock.armor[k] = ItemStack::EMPTY;
                crate::shim::sfx::break_block();
            } else {
                p.stock.armor[k] = s;
            }
        }
    }
}

fn take_hit_player(p: &mut Player, raw: i32, armoured: bool) -> i32 {
    if raw <= 0 || mode::creative() {
        return 0;
    }
    let fresh = if p.hurt_cd == 0 {
        p.hurt_cd = PLAYER_HURT_CD;
        raw
    } else if raw > p.last_hurt {
        raw - p.last_hurt
    } else {
        return 0;
    };
    p.last_hurt = raw;
    let dmg = if armoured {
        let d = armored(fresh, p);
        wear_armor_player(p, fresh);
        p.exhaustion += EXH_DAMAGE;
        d
    } else {
        fresh
    };
    p.health -= dmg;
    dmg
}

fn is_sturdy(b: u8) -> bool {
    b != AIR
        && crate::shape::solid(b) == crate::shape::Solid::Full
        && !crate::shape::is_shape(b)
        && !crate::is_water(b)
        && !crate::is_lava(b)
        && !blocks::is_cross_plant(b)
}

fn shape_solid_for_place(item: u8) -> bool {
    use crate::shape::Solid;
    match crate::shape::solid(item) {
        Solid::No => false,
        _ => true,
    }
}

pub fn furnace_smelt_result(item: u8) -> u8 {
    match item {
        crate::IRON_ORE => crate::IRON_INGOT,
        crate::SAND => crate::GLASS,
        crate::COBBLE => crate::STONE,
        crate::RAW_MEAT => crate::COOKED_MEAT,
        crate::CLAY => crate::BRICK,
        _ => AIR,
    }
}

pub fn furnace_fuel_smelts(item: u8) -> u16 {
    match item {
        crate::COAL_ORE => 16, // 8 smelts * 2 half-units
        crate::WOOD | crate::PLANK => 3,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Drawing / UI
// ---------------------------------------------------------------------------
impl Game {
    pub fn draw(&mut self, fb: &mut Fb, cache: &TileCache) {
        match self.screen {
            Screen::Title => self.draw_title(fb, cache),
            Screen::LoadList { .. } => {
                self.draw_title_bg(fb, cache);
                self.draw_load_list(fb, cache);
            }
            Screen::NewWorld => {
                self.draw_title_bg(fb, cache);
                self.draw_new_world(fb, cache);
            }
            Screen::Settings { .. } => {
                self.draw_title_bg(fb, cache);
                self.draw_settings(fb);
            }
            Screen::Controls => {
                self.draw_title_bg(fb, cache);
                self.draw_controls(fb);
            }
            Screen::Credits => {
                self.draw_title_bg(fb, cache);
                self.draw_credits(fb);
            }
            Screen::DemoList { .. } => {
                self.draw_title_bg(fb, cache);
                self.draw_demo_list(fb);
            }
            Screen::DemoBlocks { .. } => {
                self.draw_title_bg(fb, cache);
                self.draw_demo_blocks(fb);
            }
            Screen::RecordChoice { kind } => {
                self.draw_world_scene(fb, cache);
                self.draw_record_choice(fb, kind);
            }
            Screen::World | Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_)
            | Screen::Pause | Screen::SignEdit { .. } | Screen::Jukebox | Screen::Dead => {
                self.draw_world_scene(fb, cache);
                if self.screen == Screen::World && !self.hud_hidden {
                    let fl = render::sky_light_weather(
                        self.save.day,
                        self.sim.rain(),
                        self.sim.thunder(),
                        self.sim.flash(),
                    );
                    let tool = self.save.player.held_tool();
                    render::draw_held_item(
                        fb,
                        cache,
                        self.held_item(),
                        tool,
                        self.game_tick as u32,
                        self.swing,
                        fl.daylight,
                    );
                }
                if !(self.hud_hidden && self.screen == Screen::World) {
                    self.draw_hud(fb, cache);
                }
                match self.screen {
                    Screen::Inventory => self.draw_inventory(fb, cache),
                    Screen::Chest(_) => self.draw_chest(fb, cache),
                    Screen::Furnace(_) => self.draw_furnace(fb, cache),
                    Screen::Pause => self.draw_pause(fb),
                    Screen::SignEdit { .. } => self.draw_sign_edit(fb, cache),
                    Screen::Jukebox => self.draw_jukebox(fb),
                    Screen::Dead => self.draw_dead(fb),
                    _ => {}
                }
                if self.demo.recording() {
                    fb.text(286, 6, "REC", (0xFF, 0x60, 0x50), 1);
                } else if self.demo.playing() {
                    fb.text(278, 6, "DEMO", (0xFF, 0xE0, 0x80), 1);
                }
            }
        }
        // Brightness overlay from the shared settings record.
        let b = self.brightness();
        if b != 0 {
            let a = (b.unsigned_abs() as f32 * 0.035).min(0.5);
            if b > 0 {
                fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(255, 255, 255), a);
            } else {
                fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), a);
            }
        }
    }

    fn ensure_title_vista(&mut self) {
        if self.has_world || self.title_vista_ready {
            return;
        }
        self.title_vista_ready = true;
        mode::reset();
        self.world.clear(0, 0);
        let (bx, bz) = crate::terrain::pick_spawn(0, 8, 8);
        self.title_spawn = (bx, bz);
        let edits = Edits::new();
        self.world.ensure_ring_order(bx, bz, &edits, 2);
    }

    fn draw_title_bg(&mut self, fb: &mut Fb, cache: &TileCache) {
        self.ensure_title_vista();
        let (bx, bz) = self.title_spawn;
        let day = self.title_t % DAY_LEN;
        let yaw_q = self.title_t.wrapping_mul(5) & 0x0FFF;
        let yaw = yaw_q as f32 * std::f32::consts::TAU / 4096.0;
        let pitch_q = (-340i32) & 0x0FFF;
        let pitch = pitch_q as f32 * std::f32::consts::TAU / 4096.0;
        let sy = self.world.surface_y(self.world.dim, bx, bz);
        let cam = render::Camera {
            x: bx as f32 + 0.5,
            y: (sy + 4) as f32,
            z: bz as f32 + 0.5,
            yaw,
            pitch,
            roll: 0.0,
        };
        render::render_scene(
            fb,
            cache,
            &self.world,
            &cam,
            day,
            Pick::NONE,
            2,
            0,
            0,
            0,
            false,
        );
    }

    fn draw_title(&mut self, fb: &mut Fb, cache: &TileCache) {
        self.draw_title_bg(fb, cache);
        // Drop-shadowed title mark, matching the PS1 title layout.
        fb.text_centered(43, "VoXide", (0x20, 0x20, 0x28), 3);
        fb.text_centered(40, "VoXide", (0xF4, 0xF4, 0xF4), 3);
        fb.text_centered(72, "DELUXE", (0x20, 0x20, 0x28), 2);
        fb.text_centered(70, "DELUXE", (0xE8, 0xD8, 0x80), 2);
        // Splash text cycles every ~5 seconds, same list as PS1.
        const SPLASHES: [&str; 36] = [
            "NOW WITH 2MB OF RAM!",
            "ALSO TRY CELESTE!",
            "RUNS ON REAL HARDWARE!",
            "AFFINE TEXTURES FOREVER!",
            "GTE GO BRRR!",
            "FITS ON ONE CD!",
            "SAVES TO MEMORY CARD!",
            "WOBBLY VERTICES INSIDE!",
            "MADE WITH RUST!",
            "NO DISC 2 REQUIRED!",
            "PRESS X TO CRAFT!",
            "NOT AN N64 GAME!",
            "LOADS IN ONE BAR!",
            "MARIO WHO?",
            "NO WEENIES ALLOWED!",
            "A Z-BUFFER? WHAT'S THAT?",
            "TOTALLY WONT EAT YOUR MEMORY CARD!",
            "PROBABLY WORKS ON PS2!",
            "PRO PLUS ULTRA MAX",
            "WHAT'S THIS? A GAME FOR ANTS?",
            "CLAUDE, PORT MINECRAFT TO THE\nPS1, MAKE NO MISTAKES",
            "WORLD EDIT LIMIT- NEVERMIND.",
            "PROBABLY PLAYABLE!",
            "99% BUG!",
            "TEMPORARY MODELS, THEY SAID...",
            "FEATURING MEOWZIE FROM THE\nMEOWZIE'S ADVENTURE SERIES!",
            "OUT OF MEMORY!",
            "BANNED IN 6421 COUNTRIES!",
            "OR IS IT?",
            "THE CPU IS MELTING!",
            "DOOR STUCK DOOOR STUCCKKKK!",
            "DO NOT REDEEEMM!!!!",
            "MEOW MA MEOW MEOW!",
            "PS1 FOREVER!",
            "LEGALLY DISTINCT!",
            "HERE TO CONTACT YOU ABOUT YOUR\nCAR'S EXTENDED WARRANTY!",
        ];
        let sp = SPLASHES[((self.title_t / 300) as usize) % SPLASHES.len()];
        let col = if (self.title_t / 10) % 2 == 0 {
            (0xFF, 0xFF, 0x40)
        } else {
            (0xD8, 0xD8, 0x20)
        };
        let mut y0 = if sp.contains('\n') { 82i32 } else { 92i32 };
        let mut line_start = 0usize;
        let bytes = sp.as_bytes();
        while line_start <= bytes.len() {
            let mut line_end = line_start;
            while line_end < bytes.len() && bytes[line_end] != b'\n' {
                line_end += 1;
            }
            let n = (line_end - line_start) as i32;
            let x0 = 320 - 14 - n * 8;
            for (i, idx) in (line_start..line_end).enumerate() {
                let ch = &sp[idx..idx + 1];
                let phase = self
                    .title_t
                    .wrapping_mul(64)
                    .wrapping_add(idx as u32 * 300)
                    & 0x0FFF;
                let wave = (phase as f32 * std::f32::consts::TAU / 4096.0).sin() * 3.0;
                let x = x0 + i as i32 * 8;
                let y = y0 - (i as i32 * 2) / 3 + wave.round() as i32;
                fb.text_plain(x + 1, y + 1, ch, (0x30, 0x30, 0x08), 1);
                fb.text_plain(x, y, ch, col, 1);
            }
            line_start = line_end + 1;
            y0 += 10;
            if line_end == bytes.len() {
                break;
            }
        }
        let items = [
            "PLAY GAME",
            "CONTROLS",
            "SETTINGS",
            "CREDITS",
            "ATTRACT MODE",
        ];
        for (i, s) in items.iter().enumerate() {
            let y = 108 + i as i32 * 20;
            let sel = i == self.menu_sel;
            let (x, w, h) = (100i32, 120i32, 18i32);
            fb.fill_rect(x, y, w, h, render::rgb(0, 0, 0));
            let top = if sel { 0xA6 } else { 0x8B };
            let bot = if sel { 0x8B } else { 0x6E };
            fb.fill_rect(x + 1, y + 1, w - 2, h / 2 - 1, render::rgb(top, top, top));
            fb.fill_rect(x + 1, y + h / 2, w - 2, h - h / 2 - 1, render::rgb(bot, bot, bot));
            let hi = if sel { 0xFF } else { 0xC6 };
            fb.fill_rect(x + 1, y + 1, w - 2, 1, render::rgb(hi, hi, hi));
            fb.fill_rect(x + 1, y + 1, 1, h - 2, render::rgb(hi, hi, hi));
            fb.fill_rect(x + 1, y + h - 2, w - 2, 1, render::rgb(0x37, 0x37, 0x37));
            fb.fill_rect(x + w - 2, y + 1, 1, h - 2, render::rgb(0x37, 0x37, 0x37));
            let tx = x + (w - s.len() as i32 * 8) / 2;
            let c = if sel { (0xFF, 0xFF, 0xA0) } else { (0xE0, 0xE0, 0xE0) };
            fb.text_plain(tx, y + 5, s, c, 1);
        }
        if !self.title_notice.is_empty() {
            let c = (0xFF, 0xB8, 0x68);
            fb.text_centered(210, &self.title_notice, c, 1);
        } else if !self.demo.notice.is_empty() {
            let c = (0xFF, 0xB8, 0x68);
            fb.text_centered(210, &self.demo.notice, c, 1);
        }
        fb.text(6, 228, concat!("V", env!("CARGO_PKG_VERSION")), (0xC8, 0xC8, 0xD0), 1);
    }

    fn draw_new_world(&mut self, fb: &mut Fb, _cache: &TileCache) {
        fb.fill_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0x18, 0x14, 0x10));
        fb.text_centered(8, "CREATE NEW WORLD", (0xF0, 0xF0, 0xF0), 1);
        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let name = if self.new_world.name_text.is_empty() {
            "WORLD".to_string()
        } else {
            self.new_world.name_text.clone()
        };
        let seed = if self.new_world.seed_text.is_empty() {
            "RANDOM".to_string()
        } else {
            self.new_world.seed_text.clone()
        };
        let rows = [
            format!("NAME: {}", name),
            format!("SEED: {}", seed),
            "WORLD SIZE: ENDLESS".to_string(),
            format!(
                "WORLD TYPE: {}",
                if self.new_world.flat {
                    "FLAT"
                } else if self.new_world.sky {
                    "SKY ISLANDS"
                } else {
                    "NORMAL"
                }
            ),
            format!("DIFFICULTY: {}", if self.new_world.peaceful { "PEACEFUL" } else { "NORMAL" }),
            format!("GAME MODE: {}", if self.new_world.creative { "CREATIVE" } else { "SURVIVAL" }),
        ];
        for (i, s) in rows.iter().enumerate() {
            let y = 30 + i as i32 * 16;
            if self.new_world.sel == i {
                fb.fill_rect(34, y - 3, 252, 11, render::rgb(0x40, 0x70, 0xE0));
            }
            let c = if self.new_world.sel == i { white } else { grey };
            fb.text_plain(42, y, s, c, 1);
        }
        let button_y = 136i32;
        if self.new_world.sel == 6 {
            fb.fill_rect(34, button_y - 3, 252, 13, render::rgb(0x40, 0x70, 0xE0));
        }
        fb.text(42, button_y, "CREATE WORLD", if self.new_world.sel == 6 { white } else { grey }, 1);
        if self.new_world.sel == 7 {
            fb.fill_rect(34, button_y + 14, 252, 13, render::rgb(0x40, 0x70, 0xE0));
        }
        fb.text_centered(button_y + 17, "BACK", if self.new_world.sel == 7 { white } else { grey }, 1);
        if self.new_world_error {
            fb.text_centered(180, "SEED MUST BE A NUMBER", (0xFF, 0xD0, 0x60), 1);
        }
        fb.text_centered(224, "ENTER: SELECT   ESC: BACK", white, 1);
    }

    fn draw_load_list(&mut self, fb: &mut Fb, _cache: &TileCache) {
        self.draw_title_bg(fb, _cache);
        fb.text_centered(12, "WORLDS", (0xF0, 0xF0, 0xF0), 2);
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(16, 34, 288, 172, p);
        fb.outline(16, 34, 288, 172, render::rgb(20, 20, 20));
        let n = self.load_entries.len() + 1;
        let vis = 8usize;
        let start = if n <= vis {
            0
        } else {
            self.load_sel.saturating_sub(3).min(n - vis)
        };
        for row in 0..vis {
            let i = start + row;
            if i >= n {
                break;
            }
            let y = 42 + row as i32 * 15;
            let sel = i == self.load_sel;
            if sel {
                fb.fill_rect(22, y - 2, 276, 13, render::rgb(0x55, 0x66, 0x99));
            }
            let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x28, 0x28, 0x30) };
            if i == 0 {
                fb.text_plain(26, y, "CREATE NEW WORLD", c, 1);
            } else if let Some(e) = self.load_entries.get(i - 1) {
                let name = save::clean_name_str(&e.name);
                let mode = match e.summary {
                    Some(s) if s.flags & 1 != 0 => "CREATIVE",
                    Some(_) => "SURVIVAL",
                    None => "UNREADABLE",
                };
                let line = format!("{:02} {:10} {:3} BLKS  {}", e.slot + 1, name, e.blocks, mode);
                fb.text_plain(26, y, &line, c, 1);
            }
        }
        if n > vis {
            fb.text_plain(250, 38, &format!("{}/{}", self.load_sel + 1, n), (0x30, 0x30, 0x40), 1);
        }
        if self.load_sel > 0 {
            if let Some(e) = self.load_entries.get(self.load_sel - 1) {
                if let Some(sm) = e.summary {
                    let mode = if sm.flags & 1 != 0 { "CREATIVE" } else { "SURVIVAL" };
                    let ty = if sm.flags & 2 != 0 {
                        "FLAT"
                    } else if sm.flags & 8 != 0 {
                        "SKY ISLANDS"
                    } else {
                        "NORMAL WORLD"
                    };
                    let diff = if sm.flags & 4 != 0 { "PEACEFUL" } else { "NORMAL" };
                    let dim = match sm.dim {
                        1 => "INFERNO",
                        2 => "VOID",
                        _ => "OVERWORLD",
                    };
                    fb.text_centered(166, &format!("{}  {}  {}", mode, ty, diff), (0x28, 0x28, 0x30), 1);
                    fb.text_centered(
                        178,
                        &format!(
                            "DAY {}  EDITS {}  {}  HP {}  V{}",
                            sm.day / DAY_LEN,
                            sm.edits,
                            dim,
                            sm.health,
                            sm.version
                        ),
                        (0x28, 0x28, 0x30),
                        1,
                    );
                }
            }
        }
        if self.load_entries.is_empty() && self.load_sel > 0 {
            fb.text_centered(100, "NO SAVES ON THIS CARD", (0x50, 0x20, 0x20), 1);
        }
        if let Some(err) = &self.load_error {
            fb.text_centered(194, err, (0xB0, 0x20, 0x20), 1);
        }
        fb.text(20, 214, "W/S: SELECT ENTER: LOAD C: COPY DEL: ERASE T: DEMOS ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_demo_list(&mut self, fb: &mut Fb) {
        fb.text_centered(12, "DEMOS", (0xF0, 0xF0, 0xF0), 2);
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(16, 34, 288, 172, p);
        fb.outline(16, 34, 288, 172, render::rgb(20, 20, 20));
        if self.demo_list.is_empty() {
            fb.text_centered(100, "NO DEMOS ON THIS CARD", (0x50, 0x20, 0x20), 1);
        } else {
            let n = self.demo_list.len();
            let vis = 9usize;
            let start = if n <= vis {
                0
            } else {
                self.demo_sel.saturating_sub(4).min(n - vis)
            };
            for row in 0..vis {
                let i = start + row;
                if i >= n {
                    break;
                }
                let e = self.demo_list[i];
                let y = 42 + row as i32 * 15;
                let sel = i == self.demo_sel;
                if sel {
                    fb.fill_rect(22, y - 2, 276, 13, render::rgb(0x55, 0x66, 0x99));
                }
                let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x28, 0x28, 0x30) };
                let name = if e.valid {
                    save::clean_name_str(&e.name)
                } else {
                    "BAD DEMO".to_string()
                };
                let line = if e.valid {
                    format!(
                        "{:02} {:10} {}S {}B",
                        e.slot + 1,
                        name,
                        e.sim_ticks / 60,
                        e.blocks
                    )
                } else {
                    format!("{:02} BAD DEMO", e.slot + 1)
                };
                fb.text_plain(26, y, &line, c, 1);
            }
            if let Some(e) = self.demo_list.get(self.demo_sel) {
                if e.valid {
                    fb.text_centered(
                        166,
                        &format!("{} FRAMES  {}  {} BLOCKS", e.frames, e.slot + 1, e.blocks),
                        (0x28, 0x28, 0x30),
                        1,
                    );
                }
            }
        }
        if let Some(err) = &self.load_error {
            fb.text_centered(190, err, (0xB0, 0x20, 0x20), 1);
        }
        fb.text(16, 214, "W/S: SELECT  ENTER: PLAY  DEL: ERASE  ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_demo_blocks(&mut self, fb: &mut Fb) {
        fb.text_centered(28, "RECORD DEMO", (0xF0, 0xF0, 0xF0), 2);
        if let Screen::DemoBlocks { min, max, free, snapshot_len, chosen } = self.screen {
            let cap = crate::demo::input_cap(chosen, snapshot_len).unwrap_or(0);
            fb.text_centered(
                68,
                &format!("RECORDING SIZE: {} BLOCKS (MAX {})", chosen, max),
                (0xFF, 0xD0, 0x60),
                1,
            );
            fb.text_centered(
                88,
                &format!("FREE {}  SNAPSHOT {}  INPUT {}", free, snapshot_len, cap),
                (0x90, 0x90, 0x98),
                1,
            );
            let _ = min;
        }
        fb.text_centered(210, "< >: SIZE   ENTER: START   ESC: BACK", (0xF0, 0xF0, 0xF0), 1);
    }

    fn draw_record_choice(&mut self, fb: &mut Fb, kind: u8) {
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0x18, 0x14, 0x10), 0.88);
        let title = match kind {
            0 => "STOP RECORDING?",
            1 => "DEMO BUFFER FULL",
            _ => "RECORDING ACTIVE",
        };
        fb.text_centered(28, title, (0xF0, 0xF0, 0xF0), 2);
        if kind == 2 {
            fb.text_centered(56, "THE CARD ACTION NEEDS THE DEMO SPACE.", (0x90, 0x90, 0x98), 1);
        } else {
            fb.text_centered(
                48,
                &format!("FRAMES {}  TIME {}S", self.demo.frames(), self.demo.sim_ticks() / 60),
                (0x90, 0x90, 0x98),
                1,
            );
            fb.text_centered(
                60,
                &format!("INPUT {} / {} BYTES", self.demo.input_used(), self.demo.input_cap()),
                (0x90, 0x90, 0x98),
                1,
            );
        }
        if let Some(msg) = if !self.save_msg.is_empty() {
            Some(self.save_msg.as_str())
        } else {
            None
        } {
            fb.text_centered(84, msg, (0xFF, 0xD0, 0x60), 1);
        }
        let labels: &[&str] = match kind {
            0 => &["RESUME RECORDING", "STOP AND SAVE", "DISCARD"],
            1 => &["STOP AND SAVE", "DISCARD"],
            _ => &["SAVE DEMO FIRST", "DISCARD DEMO", "CANCEL"],
        };
        for (i, s) in labels.iter().enumerate() {
            let y = 112 + i as i32 * 22;
            let sel = i == self.demo_choice_sel.min(labels.len() - 1);
            if sel {
                fb.fill_rect(54, y - 3, 212, 14, render::rgb(0x40, 0x70, 0xE0));
            }
            let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x90, 0x90, 0x98) };
            fb.text_plain(68, y, s, c, 1);
        }
        fb.text_centered(208, "UP/DOWN: SELECT   ENTER: CHOOSE   ESC: BACK", (0xF0, 0xF0, 0xF0), 1);
    }

    fn draw_settings(&mut self, fb: &mut Fb) {
        let from_title = matches!(self.screen, Screen::Settings { from_title: true });
        let title = match self.settings_page {
            1 => "VIDEO SETTINGS",
            2 => "MUSIC & SOUNDS",
            3 => "STICK SETTINGS",
            4 => "GAMEPLAY",
            _ if from_title => "SETTINGS",
            _ => "OPTIONS",
        };
        fb.text_centered(10, title, (0xF0, 0xF0, 0xF0), 2);
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(22, 30, 276, 172, p);
        fb.outline(22, 30, 276, 172, render::rgb(20, 20, 20));
        let safe = match self.ui_scale_level {
            0 => "100%",
            1 => "90%",
            2 => "80%",
            _ => "75%",
        };
        let look_y = if self.settings.game_bytes[1] == 0 {
            100
        } else {
            self.settings.game_bytes[1]
        };
        let rows = Self::settings_page_rows(self.settings_page);
        let val = |idx: usize| -> String {
            match idx {
                0 => self.settings.brightness.label().as_str().to_string(),
                1 => safe.to_string(),
                2 => format!("{}%", self.settings.music_volume),
                3 => format!("{}%", self.settings.sfx_volume),
                4 => format!("{}%", self.settings.look_speed_percent),
                5 => if self.settings.invert_y() { "ON" } else { "OFF" }.to_string(),
                6 => if self.settings.game_flags() & (1 << 3) != 0 { "ON" } else { "OFF" }.to_string(),
                7 => format!("{}%", look_y),
                8 => if self.settings.game_flags() & (1 << 5) != 0 { "ON" } else { "OFF" }.to_string(),
                9 => if self.settings.game_flags() & (1 << 6) != 0 { "ON" } else { "OFF" }.to_string(),
                10 => if self.fps_cap_30() { "ON" } else { "OFF" }.to_string(),
                11 => if self.display_scale == 0 {
                    "AUTO".to_string()
                } else {
                    format!("{}X", self.display_scale)
                },
                12 => if self.display_fullscreen { "ON" } else { "OFF" }.to_string(),
                15 => format!("{}", self.settings.look_deadzone),
                16 => format!("{}", self.settings.move_deadzone),
                _ => String::new(),
            }
        };
        for (i, (label, key)) in rows.iter().enumerate() {
            let y = 42 + i as i32 * 16;
            let sel = i == self.settings_sel;
            if sel {
                fb.fill_rect(28, y - 3, 264, 14, render::rgb(0x55, 0x66, 0x99));
            }
            let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x28, 0x28, 0x30) };
            fb.text_plain(36, y, label, c, 1);
            if let Some(idx) = key {
                if *idx < 100 {
                    let text = val(*idx);
                    let w = font::text_width(&text, 1);
                    fb.text_plain(286 - w, y, &text, c, 1);
                }
            }
        }
        if !self.settings_msg.is_empty() {
            fb.text_plain(
                28,
                190,
                &format!(
                    "{}  {}",
                    self.settings_msg,
                    if self.settings_format_ok { "(PRESS ENTER AGAIN TO FORMAT)" } else { "" }
                ),
                (0x40, 0x20, 0x20),
                1,
            );
        }
        fb.text(24, 212, "W/S: ROW  A/D: CHANGE  ENTER: OK  ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_controls(&mut self, fb: &mut Fb) {
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(16, 14, 288, 204, p);
        fb.outline(16, 14, 288, 204, render::rgb(20, 20, 20));
        let title = if self.controls_page == 0 {
            "CONTROLS: IN THE WORLD"
        } else {
            "CONTROLS: MENUS AND PC"
        };
        fb.text_centered(22, title, (0x20, 0x20, 0x30), 1);
        let rows: &[(&str, &str)] = if self.controls_page == 0 {
            &[
                ("WASD", "MOVE (PAD LEFT STICK)"),
                ("MOUSE", "LOOK AROUND (PAD RIGHT STICK)"),
                ("SPACE", "JUMP, SWIM UP"),
                ("SHIFT", "HOLD TO SNEAK"),
                ("CTRL", "SPRINT, OR PUSH FORWARD TWICE"),
                ("LMB", "HOLD TO MINE, TAP TO HIT"),
                ("RMB", "USE, PLACE, OPEN, EAT, RIDE"),
                ("1-9 / WHEEL", "PICK THE HOTBAR SLOT (L1/R1)"),
                ("E / TAB", "INVENTORY / CRAFTING"),
                ("Q", "DROP HELD ITEM"),
                ("ESC", "PAUSE: SAVE, OPTIONS"),
                ("F3 / F1", "DEBUG / HIDE HUD"),
            ]
        } else {
            &[
                ("TAB", "PAGE INVENTORY SCREENS"),
                ("ENTER", "TAKE / PLACE STACK"),
                ("X", "TAKE HALF STACK"),
                ("T", "QUICK MOVE STACK"),
                ("R", "SORT HOTBAR"),
                ("G / U", "WEAR BEST / REMOVE ARMOR"),
                ("H", "SWAP MAIN AND OFF HAND"),
                ("V", "NEXT TOOL IN HOTBAR"),
                ("L", "TOGGLE TIME-OF-DAY LOCK"),
                ("F11", "TOGGLE FULLSCREEN"),
                ("ARROWS", "TRACK SELECT / CHANGE OPTION"),
                ("F5", "REFRESH WORLDS / DEMOS"),
            ]
        };
        for (i, (key, action)) in rows.iter().enumerate() {
            let y = 38 + i as i32 * 12;
            let kw = (key.len() as i32 * 8 + 6).max(22);
            fb.fill_rect(28, y - 2, kw, 11, render::rgb(0x30, 0x30, 0x38));
            fb.text_plain(31, y, key, (0xFF, 0xFF, 0xFF), 1);
            fb.text_plain(28 + kw + 6, y, action, (0x28, 0x28, 0x30), 1);
        }
        fb.text_plain(28, 211, "TAB: MORE   ESC: BACK", (0x20, 0x20, 0x30), 1);
        fb.text_plain(280, 211, &format!("{}/2", self.controls_page + 1), (0x20, 0x20, 0x30), 1);
    }

    fn draw_credits(&mut self, fb: &mut Fb) {
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(24, 24, 272, 188, p);
        fb.outline(24, 24, 272, 188, render::rgb(20, 20, 20));
        fb.text_centered(34, "VoXide Deluxe", (0x20, 0x20, 0x30), 2);
        let lines = [
            "ORIGINAL PROJECT BY BONNIE STUDIOS",
            "PS1 VERSION BUILT WITH PSOXIDE (GPL-2.0-OR-LATER)",
            "",
            "TEXTURES: 16x16 BLOCK TEXTURE SET (CC0)",
            "SOUNDS: KENNEY.NL & FREESOUND.ORG (CC0)",
            "MUSIC: MULULA VGM LOOPS (CC BY 4.0)",
            "  SIMPLE PIANO MUSIC VOL 1",
            "MUSIC: OPEN GAME ART CONTRIBUTORS (CC0)",
            "  BRANDON75689, ECRIVAIN, TSORTHAN GROVE,",
            "  AUGMENTALITY, BRANDON MORRIS, CYNICMUSIC",
            "",
            "NOT AFFILIATED WITH MOJANG OR MICROSOFT.",
            "NO MOJANG ASSETS, CODE OR DATA ARE USED.",
            "",
            "PC PORT: NATIVE, CROSS-COMPATIBLE SAVES",
            "WITH THE PLAYSTATION 1 MEMORY CARD FORMAT.",
        ];
        for (i, s) in lines.iter().enumerate() {
            fb.text_centered(60 + i as i32 * 10, s, (0x28, 0x28, 0x30), 1);
        }
        fb.text_centered(224, "ENTER / ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_world_scene(&mut self, fb: &mut Fb, cache: &TileCache) {
        if !self.has_world {
            fb.clear(render::rgb(20, 30, 50));
            return;
        }
        let cam = render::Camera::from_player(&self.save.player);
        let rain = self.sim.rain();
        let thunder = self.sim.thunder();
        let flash = self.sim.flash();
        let off = self.save.player.stock.offhand;
        let held_torch = self.held_item() == crate::TORCH
            || (off.item == crate::TORCH && !off.is_empty());
        render::render_scene(
            fb,
            cache,
            &self.world,
            &cam,
            self.save.day,
            self.pick,
            2,
            rain,
            thunder,
            flash,
            held_torch,
        );
        render::render_entities(fb, cache, &self.world, &cam, self.save.day, &self.sim);
        render::render_vehicles(fb, &cam, self.save.day, &self.save.vehicles, self.world.dim);
        render::draw_weather(fb, &self.sim, self.game_tick as u32);
        if self.hurt_flash > 0 {
            let a = self.hurt_flash as f32 / 24.0;
            fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(200, 0, 0), a.min(0.35));
        }
        let dark = crate::sleep::darkness();
        if dark > 0 {
            fb.blend_rect(
                0,
                0,
                fb.w as i32,
                fb.h as i32,
                render::rgb(0, 0, 0),
                (dark as f32 / 4.0).min(1.0),
            );
        }
    }

    fn draw_hud(&mut self, fb: &mut Fb, cache: &TileCache) {
        if !self.has_world {
            return;
        }
        // Crosshair.
        let cx = 160i32;
        let cy = 120i32;
        let cross = render::rgb(240, 240, 240);
        fb.fill_rect(cx - 4, cy, 9, 1, cross);
        fb.fill_rect(cx, cy - 4, 1, 9, cross);

        if self.debug {
            let p = &self.save.player;
            let bx = crate::world_to_block_x(p.x);
            let by = crate::world_to_block_y(p.y);
            let bz = crate::world_to_block_z(p.z);
            let lines = [
                format!("XYZ {},{},{}  CHUNK {},{}", bx, by, bz, crate::floor_div(bx, 16), crate::floor_div(bz, 16)),
                format!(
                    "DIM {}  DAY {}  FPS {}  EDITS {}/{}  TICK {}",
                    self.world.dim,
                    self.save.day / 60,
                    self.fps,
                    self.save.edits.len(),
                    crate::edits::CAP,
                    self.game_tick
                ),
                format!(
                    "HP {} FOOD {} SAT {} MODE {}{}{}",
                    p.health,
                    p.food,
                    p.saturation,
                    if mode::creative() { "C" } else { "-" },
                    if mode::flat() { "F" } else if mode::sky() { "S" } else { "-" },
                    if mode::peaceful() { "P" } else { "-" }
                ) + &if mode::time_locked() { "  TIME LOCK" } else { "" },
            ];
            for (i, s) in lines.iter().enumerate() {
                fb.text(4, 4 + i as i32 * 10, s, (240, 240, 240), 1);
            }
            if self.pick.hit {
                let b = self.world.get(self.world.dim, self.pick.bx, self.pick.by, self.pick.bz);
                let s = format!(
                    "TARGET {} ({},{},{})",
                    blocks::block_name(b),
                    self.pick.bx,
                    self.pick.by,
                    self.pick.bz
                );
                fb.text(4, 34, &s, (255, 240, 170), 1);
            }
        }

        // Hotbar layout: real slot stacks with counts + durability bars.
        let slot_w = 18i32;
        let x0 = (fb.w as i32 - HOTBAR_VIS as i32 * slot_w) / 2;
        let y0 = fb.h as i32 - 22;
        fb.fill_rect(x0 - 2, y0 - 2, HOTBAR_VIS as i32 * slot_w + 4, slot_w + 4, render::rgb(24, 24, 30));
        let creative = mode::creative();
        for j in 0..HOTBAR_VIS {
            let sx = x0 + j as i32 * slot_w;
            draw_slot_box(fb, sx, y0);
            let st = self.save.player.stock.slots[j];
            draw_item_stack(fb, cache, sx, y0, st, creative);
            if j == self.save.player.stock.selected as usize {
                let c = render::rgb(245, 245, 245);
                fb.outline(sx - 2, y0 - 2, 21, 21, c);
                fb.outline(sx - 1, y0 - 1, 19, 19, c);
            }
        }
        // Off-hand slot left of the bar (a real stack now).
        let off = self.save.player.stock.offhand;
        if !off.is_empty() {
            let ox = x0 - 24;
            fb.fill_rect(ox - 2, y0 - 2, 21, 21, render::rgb(24, 24, 30));
            draw_slot_box(fb, ox, y0);
            draw_item_stack(fb, cache, ox, y0, off, creative);
        }
        // Hotbar caption / toast.
        let p = &self.save.player;
        let held = p.held_stack();
        let name_line = if !self.toast.is_empty() {
            self.toast.clone()
        } else if !held.is_empty() {
            if creative {
                blocks::block_name(held.item).to_string()
            } else {
                format!("{}  x{}", blocks::block_name(held.item), held.count)
            }
        } else {
            String::new()
        };
        if !name_line.is_empty() {
            let w = font::text_width(&name_line, 1);
            fb.fill_rect(160 - w / 2 - 4, y0 - 28, w + 8, 12, render::rgb(0, 0, 0));
            fb.text(160 - w / 2, y0 - 26, &name_line, (255, 255, 255), 1);
        }
        // XP bar, hearts, hunger.
        let xp_y = y0 - 6;
        fb.fill_rect(x0, xp_y, HOTBAR_VIS as i32 * slot_w, 2, render::rgb(28, 54, 28));
        let lvl = xp_level(p.xp);
        let prog = (p.xp - xp_total(lvl)).max(0) as f32;
        let span = (xp_total(lvl + 1) - xp_total(lvl)).max(1) as f32;
        let fill = (prog / span * (HOTBAR_VIS as i32 * slot_w) as f32) as i32;
        if fill > 0 {
            fb.fill_rect(x0, xp_y, fill, 2, render::rgb(110, 235, 70));
        }
        // hearts
        let hx = 8i32;
        let hy = xp_y - 10;
        let hearts = ((p.health + 1) / 2).clamp(0, 10) as i32;
        for i in 0..10 {
            let (r, g, b) = if i < hearts { (208, 36, 36) } else { (46, 24, 24) };
            let x = hx + i * 9;
            fb.fill_rect(x, hy, 3, 2, render::rgb(r, g, b));
            fb.fill_rect(x + 4, hy, 3, 2, render::rgb(r, g, b));
            fb.fill_rect(x, hy + 2, 7, 2, render::rgb(r, g, b));
            fb.fill_rect(x + 1, hy + 4, 5, 1, render::rgb(r, g, b));
            fb.fill_rect(x + 2, hy + 5, 3, 1, render::rgb(r, g, b));
            fb.fill_rect(x + 3, hy + 6, 1, 1, render::rgb(r, g, b));
        }
        // hunger
        let fx0 = fb.w as i32 - 8 - 10 * 9;
        let pips = ((p.food + 1) / 2).clamp(0, 10) as i32;
        for i in 0..10 {
            let c = if i < pips { (190, 130, 50) } else { (50, 38, 22) };
            fb.fill_rect(fx0 + i * 9, hy, 7, 7, render::rgb(c.0, c.1, c.2));
        }
        // Armour pips
        let (ap, _) = armor_points(p);
        if ap > 0 {
            let y = hy - 9;
            for i in 0..10 {
                let full = (i + 1) * 2 <= ap;
                if full {
                    fb.fill_rect(8 + i * 9, y, 7, 5, render::rgb(184, 184, 196));
                }
            }
        }
        // Chunk label above the HUD.
        let cx_b = crate::floor_div(crate::world_to_block_x(p.x), 16);
        let cz_b = crate::floor_div(crate::world_to_block_z(p.z), 16);
        let chunk_label = format!("CHUNK {},{}", cx_b, cz_b);
        let cw = font::text_width(&chunk_label, 1);
        fb.fill_rect(160 - cw / 2 - 3, hy - 22, cw + 6, 11, render::rgb(16, 16, 22));
        fb.text(160 - cw / 2, hy - 20, &chunk_label, (200, 220, 255), 1);
        // Air bubbles while submerged.
        if p.air < MAX_AIR {
            let bubbles = ((p.air.max(0) * 10 / MAX_AIR).clamp(0, 10)) as i32;
            let bx0 = (fb.w as i32 - 10 * 9) / 2;
            for i in 0..bubbles {
                fb.fill_rect(bx0 + i * 9, hy - 13, 7, 5, render::rgb(80, 150, 230));
            }
        }
        // Void dragon boss bar.
        if let Some((hp, max)) = crate::mob::dragon_status() {
            let bw = 120i32;
            let bx = (fb.w as i32 - bw) / 2;
            let by = 20;
            fb.fill_rect(bx, by, bw, 6, render::rgb(30, 10, 20));
            let filled = (hp.max(0) as i32 * bw / max.max(1) as i32).clamp(0, bw);
            fb.fill_rect(bx, by, filled, 6, render::rgb(190, 40, 150));
            fb.text_centered(by + 9, "VOID DRAGON", (240, 200, 240), 1);
        }
    }

    fn draw_inventory(&mut self, fb: &mut Fb, cache: &TileCache) {
        let creative = mode::creative();
        let page = self.inv.page;
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.55);
        draw_panel(fb, 8, 3, 304, 207);
        fb.text(8 + (304 - font::text_width("INVENTORY", 1)) / 2, 8, "INVENTORY", (0x20, 0x20, 0x30), 1);
        let pgs = self.inv_page_count();
        fb.text(292, 8, &format!("{}/{}", page as usize + 1, pgs), (0x30, 0x30, 0x40), 1);
        if page == 2 {
            self.draw_recipe_page(fb, cache);
            return;
        }
        const SLOT: i32 = 18;
        const GRID_X: i32 = 79;
        const GRID_Y: i32 = 53;
        if page == 0 {
            fb.text(GRID_X, 40, "STORAGE", (0x20, 0x20, 0x30), 1);
            for cy in 0..4usize {
                for cx in 0..9usize {
                    let src = Self::inv_storage_loc(cx, cy);
                    let x = GRID_X + cx as i32 * SLOT;
                    let y = GRID_Y + cy as i32 * SLOT;
                    draw_slot_with(fb, cache, x, y, src.and_then(|s| Some(self.inv_get_src(s))), creative);
                    if cy == 3 && cx == self.save.player.stock.selected as usize {
                        fb.outline(x - 2, y - 2, 21, 21, render::rgb(0xB0, 0xB0, 0xB8));
                        fb.outline(x - 1, y - 1, 19, 19, render::rgb(0xB0, 0xB0, 0xB8));
                    }
                    if src.is_some() && cx == self.inv.cur_x && cy == self.inv.cur_y {
                        draw_cursor_box(fb, x, y);
                        if !self.inv.carry.is_empty() {
                            draw_item_stack(fb, cache, x, y, self.inv.carry, creative);
                        }
                    }
                }
            }
            self.draw_slot_prompt(fb);
        } else if page == 1 {
            fb.text(GRID_X, 40, "PLAYER", (0x20, 0x20, 0x30), 1);
            for cy in 0..2usize {
                for cx in 0..9usize {
                    let src = Self::inv_player_loc(cx, cy);
                    let x = GRID_X + cx as i32 * SLOT;
                    let y = GRID_Y + cy as i32 * SLOT;
                    if let Some(s) = src {
                        draw_slot_box(fb, x, y);
                        match s {
                            InvSrc::Armor(i) => {
                                let st = self.save.player.stock.armor[i];
                                if st.is_empty() {
                                    fb.draw_tile(
                                        cache,
                                        blocks::armor_tile(i),
                                        x + 1,
                                        y + 1,
                                        1,
                                        (48, 48, 58),
                                    );
                                } else {
                                    draw_item_stack(fb, cache, x, y, st, creative);
                                }
                            }
                            InvSrc::Offhand => {
                                let st = self.save.player.stock.offhand;
                                if st.is_empty() {
                                    fb.draw_tile(
                                        cache,
                                        tex::T_I_BOW,
                                        x + 1,
                                        y + 1,
                                        1,
                                        (48, 48, 58),
                                    );
                                } else {
                                    draw_item_stack(fb, cache, x, y, st, creative);
                                }
                            }
                            _ => {}
                        }
                        if cx == self.inv.cur_x && cy == self.inv.cur_y {
                            draw_cursor_box(fb, x, y);
                            if !self.inv.carry.is_empty() {
                                draw_item_stack(fb, cache, x, y, self.inv.carry, creative);
                            }
                        }
                    }
                }
            }
            // Stats beside the armor row.
            let p = &self.save.player;
            let (pts, _) = armor_points(p);
            fb.text_plain(GRID_X + 120, 56, &format!("ARMOR DEF {}", pts), (0x20, 0x20, 0x30), 1);
            let (tc, tt) = p.held_tool();
            let held = p.held_stack();
            let held_txt = if held.is_empty() {
                "HAND EMPTY".to_string()
            } else {
                format!("HELD {} T{}", short_name(held.item), tt.max(tc))
            };
            fb.text_plain(GRID_X + 120, 70, &held_txt, (0x20, 0x20, 0x30), 1);
            fb.text_plain(GRID_X + 120, 84, "ENTER: TAKE/PLACE  X: HALF", (0x40, 0x40, 0x50), 1);
            fb.text_plain(GRID_X + 120, 98, "T: QUICK MOVE  R: SORT HOTBAR", (0x40, 0x40, 0x50), 1);
            fb.text_plain(GRID_X + 120, 112, "G: WEAR BEST  U: REMOVE ARMOR", (0x40, 0x40, 0x50), 1);
            fb.text_plain(GRID_X + 120, 126, "H: SWAP OFFHAND  V: NEXT TOOL", (0x40, 0x40, 0x50), 1);
            self.draw_slot_prompt(fb);
        } else {
            let tab = page as usize - 3;
            let name = crate::layout::tab_name(tab);
            fb.text(GRID_X, 40, name, (0x20, 0x20, 0x30), 1);
            let table = Self::catalogue_items(tab);
            let np = if table.is_empty() { 1 } else { (table.len() + 35) / 36 };
            fb.text_plain(220, 40, &format!("PAGE {}/{}  [ ] FLIP", self.inv.cat_page + 1, np), (0x20, 0x20, 0x30), 1);
            for cy in 0..4usize {
                for cx in 0..9usize {
                    let x = GRID_X + cx as i32 * SLOT;
                    let y = GRID_Y + cy as i32 * SLOT;
                    let src = self.inv_catalogue_loc(cx, cy);
                    if let Some(InvSrc::Catalogue(item)) = src {
                        draw_slot_box(fb, x, y);
                        let st = ItemStack::new(item, inventory::item_max_stack(item).max(1));
                        draw_item_stack(fb, cache, x, y, st, true);
                        if cx == self.inv.cur_x && cy == self.inv.cur_y {
                            draw_cursor_box(fb, x, y);
                            if !self.inv.carry.is_empty() {
                                draw_item_stack(fb, cache, x, y, self.inv.carry, creative);
                            }
                        }
                    }
                }
            }
            let text = if self.inv.carry.is_empty() {
                "ENTER TAKE  T ADD  Q BACK  TAB PAGE"
            } else {
                "ENTER TAKE  T ADD  Q DROP  TAB PAGE"
            };
            fb.text_plain(16, 194, text, (0xA8, 0xA8, 0xA8), 1);
        }
    }

    fn draw_slot_prompt(&self, fb: &mut Fb) {
        let text = if self.inv.carry.is_empty() {
            "ENTER TAKE  X HALF  T QUICK  Q BACK  TAB PAGE"
        } else {
            "ENTER TAKE  X HALF  T QUICK  Q DROP  TAB PAGE"
        };
        fb.text_plain(16, 194, text, (0xA8, 0xA8, 0xA8), 1);
    }

    fn draw_recipe_page(&mut self, fb: &mut Fb, cache: &TileCache) {
        let _ = cache;
        let px = 8;
        let py = 8;
        let pw = 304;
        fb.text(px + 8, py + 18, "RECIPES", (0x20, 0x20, 0x30), 1);
        fb.text(
            px + pw - 110,
            py + 18,
            if self.craft.at_bench { "AT CRAFTING TABLE" } else { "POCKET RECIPES" },
            (0x20, 0x20, 0x30),
            1,
        );
        let tabs = ["BLOCKS", "GEAR", "ITEMS", "FOOD"];
        let mut tx = px + 8;
        for (i, t) in tabs.iter().enumerate() {
            let sel = i == self.craft.tab;
            let w = font::text_width(t, 1) + 6;
            if sel {
                fb.fill_rect(tx - 2, py + 28, w, 12, render::rgb(0x55, 0x66, 0x99));
            }
            fb.text(tx, py + 30, t, if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) }, 1);
            tx += w + 8;
        }
        fb.text(px + pw - 70, py + 30, &format!("TAB:{}", self.craft.tab + 1), (0x40, 0x40, 0x50), 1);
        let recs = self.visible_recipes();
        let list_x = px + 8;
        let list_y = py + 46;
        let row_h = 13;
        let vis = 12usize;
        self.clamp_craft_sel();
        for row in 0..vis {
            let idx = self.craft.scroll + row;
            let y = list_y + row as i32 * row_h;
            if idx >= recs.len() {
                break;
            }
            let ri = recs[idx];
            let r = recipes::recipe(ri);
            let r = &r;
            let sel = idx == self.craft.sel;
            if sel {
                fb.fill_rect(list_x - 2, y - 1, 288, row_h - 1, render::rgb(0x55, 0x66, 0x99));
            }
            let can = recipes::can_craft(ri, &self.save.player);
            let col = if sel {
                (255, 255, 255)
            } else if can {
                (0x18, 0x50, 0x20)
            } else {
                (0x40, 0x40, 0x48)
            };
            fb.text_plain(list_x, y, r.label, col, 1);
            let mut need = String::new();
            for k in 0..r.n_in as usize {
                if k > 0 {
                    need.push('+');
                }
                need.push_str(&format!("{} {}", r.in_qty[k], short_name(r.in_item[k])));
            }
            fb.text_plain(list_x + 130, y, &need, col, 1);
        }
        fb.text_plain(
            px + 8,
            180,
            &format!(
                "W/S: RECIPE  A/D: TAB  ENTER: CRAFT  SHIFT+ENTER: MAX  C: FILTER {}",
                if self.craft.hide { "ON" } else { "OFF" }
            ),
            (0x28, 0x28, 0x30),
            1,
        );
        fb.text_plain(
            px + 8,
            194,
            "G: WEAR  U: REMOVE  V: NEXT TOOL  H: OFFHAND  Q/ESC/TAB: CLOSE/PAGE",
            (0x28, 0x28, 0x30),
            1,
        );
    }

    fn draw_chest(&mut self, fb: &mut Fb, cache: &TileCache) {
        let idx = match self.screen {
            Screen::Chest(i) => i,
            _ => return,
        };
        self.inv.open_idx = idx;
        let creative = mode::creative();
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.55);
        draw_panel(fb, 8, 3, 304, 207);
        fb.text(8 + (304 - font::text_width("CHEST", 1)) / 2, 8, "CHEST", (0x20, 0x20, 0x30), 1);
        const SLOT: i32 = 18;
        const GRID_X: i32 = 79;
        const CHEST_Y: i32 = 40;
        const MAIN_Y: i32 = 110;
        const HOT_Y: i32 = 174;
        for cy in 0..7usize {
            let y = if cy < 3 {
                CHEST_Y + cy as i32 * SLOT
            } else if cy < 6 {
                MAIN_Y + (cy as i32 - 3) * SLOT
            } else {
                HOT_Y
            };
            for cx in 0..9usize {
                let src = Self::inv_chest_loc(cx, cy);
                let x = GRID_X + cx as i32 * SLOT;
                let st = src.and_then(|s| Some(self.inv_get_src(s)));
                draw_slot_with(fb, cache, x, y, st, creative);
                if src.is_some() && cx == self.inv.cur_x && cy == self.inv.cur_y {
                    draw_cursor_box(fb, x, y);
                    if !self.inv.carry.is_empty() {
                        draw_item_stack(fb, cache, x, y, self.inv.carry, creative);
                    }
                }
            }
        }
        self.draw_slot_prompt(fb);
    }

    fn draw_furnace(&mut self, fb: &mut Fb, cache: &TileCache) {
        let idx = match self.screen {
            Screen::Furnace(i) => i,
            _ => return,
        };
        self.inv.open_idx = idx;
        let creative = mode::creative();
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.55);
        draw_panel(fb, 8, 3, 304, 207);
        fb.text(8 + (304 - font::text_width("FURNACE", 1)) / 2, 8, "FURNACE", (0x20, 0x20, 0x30), 1);
        const SLOT: i32 = 18;
        const GRID_X: i32 = 79;
        const TOP_Y: i32 = 48;
        const MAIN_Y: i32 = 94;
        const HOT_Y: i32 = 154;
        for cy in 0..5usize {
            let y = if cy == 0 {
                TOP_Y
            } else if cy <= 3 {
                MAIN_Y + (cy as i32 - 1) * SLOT
            } else {
                HOT_Y
            };
            for cx in 0..9usize {
                let src = Self::inv_furn_loc(cx, cy);
                let x = GRID_X + cx as i32 * SLOT;
                let st = src.and_then(|opt| match opt {
                    InvSrc::FurnFuel => None,
                    other => Some(self.inv_get_src(other)),
                });
                draw_slot_with(fb, cache, x, y, st, creative);
                if matches!(src, Some(InvSrc::FurnFuel)) {
                    let fuel = self
                        .save
                        .furnaces
                        .get(idx)
                        .map(|f| f.fuel)
                        .unwrap_or(0);
                    if fuel > 0 {
                        let st = ItemStack::new(crate::COAL_ORE, 1);
                        draw_item_stack(fb, cache, x, y, st, true);
                    }
                }
                if src.is_some() && cx == self.inv.cur_x && cy == self.inv.cur_y {
                    draw_cursor_box(fb, x, y);
                    if !self.inv.carry.is_empty() {
                        draw_item_stack(fb, cache, x, y, self.inv.carry, creative);
                    }
                }
            }
        }
        fb.text_plain(GRID_X + 2 * SLOT, TOP_Y - 11, "IN", (0x20, 0x20, 0x30), 1);
        fb.text_plain(GRID_X + 4 * SLOT, TOP_Y - 11, "FUEL", (0x20, 0x20, 0x30), 1);
        fb.text_plain(GRID_X + 6 * SLOT, TOP_Y - 11, "OUT", (0x20, 0x20, 0x30), 1);
        let pg = self
            .save
            .furnaces
            .get(idx)
            .map(|f| f.progress as i32)
            .unwrap_or(0);
        let w = (pg * 36 / 600).clamp(0, 36);
        if w > 0 {
            fb.fill_rect(GRID_X + 3 * SLOT + 2, TOP_Y + 6, w, 3, render::rgb(240, 160, 50));
        }
        let fuel_txt = self
            .save
            .furnaces
            .get(idx)
            .map(|f| {
                if f.fuel % 2 == 0 {
                    format!("{} SMELTS", f.fuel / 2)
                } else {
                    format!("{}.5 SMELTS", f.fuel / 2)
                }
            })
            .unwrap_or_default();
        fb.text_plain(GRID_X + 4 * SLOT, TOP_Y + 22, &fuel_txt, (0x20, 0x20, 0x30), 1);
        let text = if self.inv.carry.is_empty() {
            "ENTER TAKE/PLACE  X HALF  T QUICK  Q/ESC BACK"
        } else {
            "ENTER TAKE/PLACE  X HALF  T QUICK  Q DROP  ESC BACK"
        };
        fb.text_plain(16, 194, text, (0xA8, 0xA8, 0xA8), 1);
    }

    fn draw_pause(&mut self, fb: &mut Fb) {
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.45);
        let px = 24;
        let py = 10;
        let pw = 272;
        let ph = 196;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        let title = if self.demo.recording() {
            "RECORDING DEMO"
        } else {
            "GAME MENU"
        };
        fb.text_centered(py + 8, title, (0x20, 0x20, 0x30), 2);
        let items = [
            "BACK TO GAME",
            "OPTIONS...",
            if mode::peaceful() { "DIFFICULTY: PEACEFUL" } else { "DIFFICULTY: NORMAL" },
            "CONTROLS",
            "SAVE WORLD",
            if self.demo.recording() {
                "STOP RECORDING..."
            } else {
                "RECORD DEMO"
            },
            "LOAD WORLD",
            "SAVE AND QUIT TO TITLE",
            "QUIT TO DESKTOP",
        ];
        for (i, s) in items.iter().enumerate() {
            let y = py + 32 + i as i32 * 15;
            let sel = i == self.menu_sel;
            if sel {
                fb.fill_rect(px + 12, y - 2, pw - 24, 13, render::rgb(0x55, 0x66, 0x99));
            }
            let c = if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) };
            fb.text_plain(px + 24, y, s, c, 1);
        }
        if !self.save_msg.is_empty() {
            fb.text_centered(py + 158, &self.save_msg, (0x50, 0x20, 0x20), 1);
        }
        fb.text_plain(px + 16, py + 172, &format!("CARD: {}", self.card_path.display()), (0x40, 0x40, 0x50), 1);
        fb.text_centered(210, "W/S: SELECT   ENTER: OK   ESC: RESUME", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_sign_edit(&mut self, fb: &mut Fb, cache: &TileCache) {
        let _ = cache;
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.5);
        let px = 40;
        let py = 60;
        let pw = 240;
        let ph = 120;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        fb.text(px + 10, py + 8, "EDIT SIGN (4 LINES x 16 CHARS)", (0x20, 0x20, 0x30), 1);
        for row in 0..4 {
            let y = py + 30 + row as i32 * 16;
            fb.fill_rect(px + 12, y - 2, pw - 24, 13, render::rgb(0x30, 0x30, 0x38));
            let start = row * 16;
            let mut s = String::new();
            for c in 0..16 {
                let b = self.sign_buf[start + c];
                s.push(if b == 0 { ' ' } else { b as char });
            }
            fb.text_plain(px + 16, y, s.trim_end(), (0xFF, 0xFF, 0xD0), 1);
            if self.sign_row == row {
                let cx = px + 16 + self.sign_col as i32 * 8;
                fb.fill_rect(cx, y, 8, 8, render::rgb(0x55, 0x66, 0x99));
            }
        }
        fb.text_plain(px + 10, py + ph - 18, "ENTER: OK   TAB: NEW LINE   ESC: CANCEL   BACKSPACE", (0x28, 0x28, 0x30), 1);
    }

    fn draw_dead(&mut self, fb: &mut Fb) {
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(120, 0, 0), 0.55);
        fb.text_centered(96, "YOU DIED", (0xFF, 0xE0, 0xE0), 3);
        if let Some((_, dx, dy, dz)) = self.last_death {
            fb.text_centered(132, &format!("DIED AT {} {} {}", dx, dy, dz), (0xFF, 0xE0, 0x90), 1);
        }
        fb.text_centered(150, "ENTER / SPACE: RESPAWN", (0xFF, 0xFF, 0xFF), 1);
    }
}

fn draw_panel(fb: &mut Fb, x: i32, y: i32, w: i32, h: i32) {
    fb.fill_rect(x, y, w, h, render::rgb(0, 0, 0));
    fb.fill_rect(x + 1, y + 1, w - 2, h - 2, render::rgb(0xC6, 0xC6, 0xC6));
    fb.fill_rect(x + 1, y + 1, w - 3, 1, render::rgb(255, 255, 255));
    fb.fill_rect(x + 1, y + 1, 1, h - 3, render::rgb(255, 255, 255));
    fb.fill_rect(x + 2, y + h - 2, w - 3, 1, render::rgb(0x55, 0x55, 0x55));
    fb.fill_rect(x + w - 2, y + 2, 1, h - 3, render::rgb(0x55, 0x55, 0x55));
}

fn draw_slot_box(fb: &mut Fb, x: i32, y: i32) {
    fb.fill_rect(x, y, 17, 17, render::rgb(30, 30, 36));
    fb.fill_rect(x + 1, y + 1, 16, 16, render::rgb(96, 96, 106));
    fb.fill_rect(x + 1, y + 1, 15, 15, render::rgb(54, 54, 62));
}

fn draw_cursor_box(fb: &mut Fb, x: i32, y: i32) {
    let c = render::rgb(0xFF, 0xE0, 0x40);
    fb.outline(x - 2, y - 2, 21, 21, c);
    fb.outline(x - 1, y - 1, 19, 19, c);
}

fn stack_tint(st: ItemStack) -> (u8, u8, u8) {
    if let Some((t, _)) = crate::armor_piece(st.item) {
        blocks::armor_tint(t)
    } else if let Some((_, tier)) = inventory::tool_item_info(st.item) {
        blocks::tool_tint(tier)
    } else {
        (128, 128, 128)
    }
}

fn draw_item_stack(
    fb: &mut Fb,
    cache: &TileCache,
    x: i32,
    y: i32,
    st: ItemStack,
    creative: bool,
) {
    if st.is_empty() {
        return;
    }
    fb.draw_tile(cache, blocks::icon_tile(st.item), x + 1, y + 1, 1, stack_tint(st));
    if st.count != 1 && !creative {
        let s = if st.count > 99 { "99".to_string() } else { format!("{}", st.count) };
        let tw = font::text_width(&s, 1);
        fb.text_plain(x + 16 - tw, y + 10, &s, (255, 255, 255), 1);
    }
    let max = inventory::item_max_durability(st.item);
    if max > 0 && st.durability > 0 && st.durability < max && !creative {
        let left = st.durability as i32;
        let m = max as i32;
        let w = (14 * left / m).max(1);
        let g = (255 * left / m) as u8;
        fb.fill_rect(x + 2, y + 13, 14, 2, render::rgb(0, 0, 0));
        fb.fill_rect(x + 2, y + 13, w, 1, render::rgb(255 - g, g, 0));
    }
}

fn draw_slot_with(
    fb: &mut Fb,
    cache: &TileCache,
    x: i32,
    y: i32,
    st: Option<ItemStack>,
    creative: bool,
) {
    draw_slot_box(fb, x, y);
    if let Some(st) = st {
        draw_item_stack(fb, cache, x, y, st, creative);
    }
}

fn armor_points(p: &Player) -> (i32, i32) {
    let (mut pts, mut tough) = (0, 0);
    for k in 0..inventory::ARMOR_SLOTS {
        let st = p.stock.armor[k];
        if !st.is_empty() && st.durability > 0 {
            if let Some((t, _)) = crate::armor_piece(st.item) {
                pts += ARMOR_POINTS[t][k];
                tough += ARMOR_TOUGH[t];
            }
        }
    }
    (pts, tough)
}

fn hud_tool(p: &Player, _target: u8) -> (u8, u8) {
    p.held_tool()
}

fn short_name(item: u8) -> &'static str {
    let n = blocks::block_name(item);
    // Compact to 6 chars for recipe rows.
    match n {
        "CRAFT TABLE" => "TABLE",
        "CRAFTING TABLE" => "TABLE",
        other => other,
    }
}

fn xp_total(l: i32) -> i32 {
    if l <= 16 {
        l * l + 6 * l
    } else if l <= 31 {
        (5 * l * l - 81 * l) / 2 + 360
    } else {
        (9 * l * l - 325 * l) / 2 + 2220
    }
}
fn xp_level(xp: i32) -> i32 {
    let mut l = 0;
    while xp_total(l + 1) <= xp {
        l += 1;
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp_card(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "voxide-pc-game-{}-{}",
            tag,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("card.mcd")
    }

    #[test]
    fn new_world_places_blocks_saves_and_loads_via_card() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("roundtrip");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.start_new_world();
        assert_eq!(g.screen, Screen::World);
        assert!(g.has_world);
        let p = &g.save.player;
        assert!(p.y > 0);
        let bx = crate::world_to_block_x(p.x);
        let bz = crate::world_to_block_z(p.z);
        let by = crate::world_to_block_y(p.y);
        // Put a marker block just above the ground beside the player.
        let (mx, my, mz) = (bx + 1, by, bz);
        g.world
            .ensure_chunk(crate::floor_div(mx, 16), crate::floor_div(mz, 16), &g.save.edits);
        assert!(g.record_set(mx, my, mz, crate::BRICK));
        // Add a chest, a furnace, a sign and an edit in another chunk.
        let mut chest = Chest::blank();
        chest.x = mx;
        chest.y = my + 1;
        chest.z = mz;
        chest.dim = 0;
        chest.slots[0] = ItemStack::new(crate::DIRT, 9);
        g.save.chests.push(chest);
        g.save.furnaces.push(Furnace {
            x: mx,
            y: my + 2,
            z: mz,
            dim: 0,
            input: crate::IRON_ORE,
            output: crate::IRON_INGOT,
            input_n: 3,
            fuel: 12,
            output_n: 1,
            progress: 100,
        });
        let slot = g.save.signs.alloc().unwrap();
        g.save.signs.set(slot, b"PC SIGN");
        g.save.edits.record(0, mx + 40, 50, mz - 40, crate::GOLD_ORE);
        g.save.edits.record(0, mx + 41, 50, mz - 40, crate::GOLD_ORE);
        g.save.player.stock.slots[0] = ItemStack::new(crate::DIRT, 42);
        g.save.player.hotbar_sync();
        g.save.player.sharpness = 2;
        g.save.player.wearing_test_marker();
        let saved_pos = (g.save.player.x, g.save.player.y, g.save.player.z);
        // First save on a missing/blank card asks; the second formats and saves.
        assert!(!g.save_current(false));
        assert_eq!(g.save_msg, "BLANK CARD: SAVE AGAIN TO FORMAT");
        assert!(g.save_current(true));
        assert_eq!(g.save_msg, "SAVED");
        assert!(path.exists());
        assert_eq!(g.cur_slot, Some(0));
        // Reopen from disk in a fresh Game and load.
        let mut h = Game::new(path.clone()).unwrap();
        let entries = save::worlds(&mut h.card);
        assert_eq!(entries.len(), 1);
        h.load_slot(entries[0].slot).unwrap();
        assert_eq!(h.screen, Screen::World);
        assert_eq!(
            (h.save.player.x, h.save.player.y, h.save.player.z),
            saved_pos
        );
        assert_eq!(h.save.player.inv_count(crate::DIRT), 42);
        assert_eq!(h.save.player.sharpness, 2);
        assert_eq!(h.save.player.stock.armor[0].item, crate::armor_item(0, 0));
        assert_eq!(
            h.save.player.stock.armor[0].durability,
            crate::ARMOR_DUR[0][0]
        );
        let dim = h.world.dim;
        h.world
            .ensure_chunk(crate::floor_div(mx, 16), crate::floor_div(mz, 16), &h.save.edits);
        assert_eq!(h.world.get(dim, mx, my, mz), crate::BRICK);
        assert_eq!(h.save.chests.len(), 1);
        assert_eq!(h.save.chests[0].slots[0].item, crate::DIRT);
        assert_eq!(h.save.chests[0].slots[0].count, 9);
        assert_eq!(h.save.furnaces.len(), 1);
        assert_eq!(h.save.furnaces[0].input_n, 3);
        assert_eq!(h.save.furnaces[0].fuel, 12);
        assert_eq!(h.save.signs.get(slot), Some(&b"PC SIGN"[..]));
        assert_eq!(h.save.edits.get(0, mx + 40, 50, mz - 40), Some(crate::GOLD_ORE));
        assert_eq!(h.save.edits.get(0, mx + 41, 50, mz - 40), Some(crate::GOLD_ORE));
        // Card image itself is still a valid PS1 filesystem.
        h.card.validate().unwrap();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn crafting_consumes_and_grants_like_the_ps1_recipe_book() {
        let mut p = Player::new_at(0, 0, 0);
        let _ = p.inv_give(crate::WOOD, 2);
        let planks = (0..recipes::recipe_count())
            .find(|&i| recipes::recipe(i).label == "PLANKS")
            .unwrap();
        assert!(recipes::can_craft(planks, &p));
        // craft_one needs a Game; exercise the recipe rules directly.
        let r = recipes::recipe(planks);
        assert_eq!(r.out, crate::PLANK);
        assert_eq!(r.out_qty, 4);
        assert_eq!(r.in_qty[0], 1);
        assert_eq!(crate::blocks::break_ticks(&p, crate::STONE, false, true) > 0, true);
        // Wood pickaxe recipe is a bench recipe.
        let pick = (0..recipes::recipe_count())
            .find(|&i| recipes::recipe(i).label == "WOOD PICKAXE")
            .unwrap();
        assert!(recipes::needs_bench(pick));
        assert!(!recipes::needs_bench(planks));
    }

    fn tick_sim(g: &mut Game, n: usize) {
        for _ in 0..n {
            let day = g.save.day % DAY_LEN;
            g.sim.tick(&mut g.world, &mut g.save, day);
        }
    }

    #[test]
    fn redstone_lever_opens_a_door_on_the_pc_port() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("redstone");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let bx = crate::world_to_block_x(g.save.player.x);
        let bz = crate::world_to_block_z(g.save.player.z);
        let by = g.world.surface_y(0, bx + 2, bz);
        assert!(g.record_set(bx + 2, by, bz, bstate::door(false, 0, false)));
        assert!(g.record_set(bx + 2, by + 1, bz, bstate::door(true, 0, false)));
        assert!(g.record_set(bx + 1, by, bz, bstate::lever(0, false)));
        assert!(g.record_set(bx + 1, by, bz, bstate::lever(0, true)));
        {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            g.sim.lever_thrown(bx + 1, by, bz);
        }
        tick_sim(&mut g, 12);
        let lower = g.world.get(0, bx + 2, by, bz);
        assert!(bstate::is_door(lower));
        assert!(bstate::door_open(lower), "powered door did not open: {lower}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn tnt_blast_breaks_placed_stone_and_logs_edits() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("tnt");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let bx = crate::world_to_block_x(g.save.player.x) + 8;
        let bz = crate::world_to_block_z(g.save.player.z);
        let by = g.world.surface_y(0, bx, bz) + 3;
        for dy in -2..=2 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    assert!(g.record_set(bx + dx, by + dy, bz + dz, crate::STONE));
                }
            }
        }
        assert!(g.record_set(bx, by, bz, crate::TNT));
        {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            assert!(crate::tnt::prime(bx, by, bz, crate::tnt::FUSE_FULL));
        }
        tick_sim(&mut g, 280);
        // A stone block beside the TNT should be gone and the hole logged.
        let mut broken = 0;
        for dy in -2..=2 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    if g.world.get(0, bx + dx, by + dy, bz + dz) == AIR
                        && g.save.edits.get(0, bx + dx, by + dy, bz + dz) == Some(AIR)
                    {
                        broken += 1;
                    }
                }
            }
        }
        assert!(broken > 0, "blast broke no logged stone cells");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn water_source_flows_downward() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("water");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let bx = crate::world_to_block_x(g.save.player.x) + 4;
        let bz = crate::world_to_block_z(g.save.player.z);
        let by = g.world.surface_y(0, bx, bz) + 6;
        assert!(g.record_set(bx, by, bz, crate::WATER));
        tick_sim(&mut g, 200);
        let below = g.world.get(0, bx, by - 1, bz);
        assert!(crate::is_water(below), "water did not flow: {below}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn killing_a_mob_drops_loot_and_xp() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("mob");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let px = g.save.player.x;
        let py = g.save.player.y;
        let pz = g.save.player.z;
        {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            crate::mob::cheat_spawn(crate::mob::PIG, px, py, pz + 64);
        }
        let slot = (0..crate::mob::CAP)
            .find(|&i| {
                let m = crate::mob::get(i);
                m.alive && m.kind == crate::mob::PIG
            })
            .expect("spawned pig");
        {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            for _ in 0..5 {
                if crate::mob::strike(slot, px, pz, 20) {
                    break;
                }
            }
        }
        tick_sim(&mut g, 2);
        assert!(!g.sim.drops.is_empty(), "mob death dropped no item");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn weather_roundtrips_through_the_ps1_save_format() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("weather");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        g.sim.weather_command(1);
        for _ in 0..320 {
            g.sim.weather_tick();
        }
        assert!(g.sim.raining());
        assert!(!g.save_current(false));
        assert!(g.save_current(true));
        let mut h = Game::new(path.clone()).unwrap();
        mode::reset();
        h.load_slot(0).unwrap();
        assert!(h.sim.raining(), "rain state lost on load");
        assert_eq!(h.save.weather_flags & 1, 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn portal_frame_lights_and_travel_switches_dimensions() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("portal");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let bx = crate::world_to_block_x(g.save.player.x) + 4;
        let bz = crate::world_to_block_z(g.save.player.z);
        let y0 = g.world.surface_y(0, bx, bz) + 1;
        // Build a 4x5 obsidian frame with a 2x3 air interior in the XY plane.
        for k in -1..=2 {
            assert!(g.record_set(bx + k, y0 - 1, bz, crate::OBSIDIAN));
            assert!(g.record_set(bx + k, y0 + 3, bz, crate::OBSIDIAN));
        }
        for h in 0..3 {
            assert!(g.record_set(bx - 1, y0 + h, bz, crate::OBSIDIAN));
            assert!(g.record_set(bx + 2, y0 + h, bz, crate::OBSIDIAN));
        }
        assert!(g.light_portal_frame(bx, y0, bz, crate::PORTAL));
        assert_eq!(g.world.get(0, bx, y0, bz), crate::PORTAL);
        assert_eq!(g.world.get(0, bx + 1, y0 + 2, bz), crate::PORTAL);
        let old_x = g.save.player.x;
        g.travel_to(crate::world::DIM_INFERNO);
        assert_eq!(g.world.dim, 1);
        assert_eq!(g.save.dim, 1);
        assert!(g.save.player.x < old_x / 4);
        // The return portal must exist near the arrival point.
        let ax = crate::world_to_block_x(g.save.player.x);
        let az = crate::world_to_block_z(g.save.player.z);
        let mut found_portal = false;
        for dx in -3..=4 {
            for dz in -3..=3 {
                for dy in -1..=4 {
                    if g.world.get(1, ax + dx, crate::world_to_block_y(g.save.player.y) + dy, az + dz)
                        == crate::PORTAL
                    {
                        found_portal = true;
                    }
                }
            }
        }
        assert!(found_portal, "no return portal built in the Inferno");
        assert!(
            g.save.edits.is_protected(0, bx >> 4, bz >> 4),
            "source portal chunk should be auto-protected"
        );
        assert!(
            g.save.edits.is_protected(1, ax >> 4, az >> 4),
            "arrival portal chunk should be auto-protected"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn sleep_is_refused_with_monsters_near_and_advances_the_clock() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("sleep");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        crate::sleep::cancel();
        let px = g.save.player.x;
        let py = g.save.player.y;
        let pz = g.save.player.z;
        {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            crate::mob::cheat_spawn(crate::mob::ZOMBIE, px + 64, py, pz);
        }
        let bx = crate::world_to_block_x(px);
        let by = crate::world_to_block_y(py);
        let bz = crate::world_to_block_z(pz);
        let near = {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            crate::sleep::monsters_near(bx, by, bz)
        };
        assert!(near, "hostile mob nearby was not seen");
        // Remove hostiles; sleeping starts, fades and offers the morning skip.
        {
            let _ctx = crate::shim::enter(&mut g.world, &mut g.save);
            crate::mob::clear();
            crate::sleep::cancel();
            crate::sleep::begin();
        }
        for _ in 0..80 {
            crate::sleep::tick(1);
        }
        assert_eq!(crate::sleep::darkness(), 4);
        assert!(crate::sleep::take_skip());
        crate::sleep::cancel();
        assert!(!crate::sleep::active());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn creative_flat_new_world_saves_mode_flags() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("flags");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.creative = true;
        g.new_world.flat = true;
        g.new_world.peaceful = true;
        g.new_world.seed_text = "1234".into();
        g.start_new_world();
        assert!(mode::creative() && mode::flat() && mode::peaceful());
        assert_eq!(g.save.seed, 1234);
        assert_eq!(g.world.surface_y(0, 8, 8), 4);
        assert!(!g.save_current(false));
        assert!(g.save_current(true));
        let mut h = Game::new(path.clone()).unwrap();
        mode::reset();
        h.load_slot(0).unwrap();
        assert!(mode::creative() && mode::flat() && mode::peaceful());
        assert_eq!(h.save.seed, 1234);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn sky_world_and_time_lock_round_trip() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("sky-lock");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.sky = true;
        g.start_new_world();
        assert!(mode::sky() && !mode::flat());
        assert_eq!(g.save.flags & mode::FLAG_SKY, mode::FLAG_SKY);
        g.save.day = 1234;
        mode::set_time_locked(true);
        g.tick_world();
        assert_eq!(g.save.day, 1234, "locked clock advanced");
        assert!(!g.save_current(false));
        assert!(g.save_current(true));
        let mut h = Game::new(path.clone()).unwrap();
        mode::reset();
        h.load_slot(0).unwrap();
        assert!(mode::sky() && !mode::flat() && mode::time_locked());
        assert_eq!(h.save.flags & (mode::FLAG_SKY | mode::FLAG_TIME_LOCK),
            mode::FLAG_SKY | mode::FLAG_TIME_LOCK);
        assert_eq!(h.save.day, 1234);
        mode::set_time_locked(false);
        h.tick_world();
        assert_eq!(h.save.day, 1235);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn adjacent_doors_get_opposite_facing_for_double_doors() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("double-door");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.flat = true;
        g.start_new_world();
        let (bx, bz) = (10, 10);
        let by = g.world.surface_y(0, bx, bz);
        // Existing door facing +Z on the left: a new right-hand door shares
        // the facing (closed panels stay coplanar), gets hinge 0, and the left
        // partner is mirrored to hinge 1 so the leaves open outward.
        assert!(g.record_set(bx, by, bz, bstate::door(false, 0, false)));
        assert!(g.record_set(bx, by + 1, bz, bstate::door(true, 0, false)));
        assert_eq!(g.double_door_plan_at(0, bx + 1, by, bz, 0), 0);
        g.mirror_double_door_partner(0, bx + 1, by, bz, 0, false);
        let lb = g.world.get(0, bx, by, bz);
        assert_eq!(bstate::door_facing(lb), 0);
        assert!(bstate::door_hinge(lb));
        // A new left-hand door is planned as hinge 1; a clear site is unchanged.
        assert_eq!(g.double_door_plan_at(0, bx - 1, by, bz, 0), 4);
        assert_eq!(g.double_door_plan_at(0, bx + 1, by, bz + 3, 0), 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn player_can_step_up_slabs_and_stairs_but_not_full_blocks() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("step-up");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.flat = true;
        g.start_new_world();
        let (bx, bz) = (12, 12);
        let sy = g.world.surface_y(0, bx, bz);
        let x = bx * BLOCK + 32;
        let z = bz * BLOCK + 32;
        let base = sy * BLOCK;
        g.world.set(0, bx, sy, bz, crate::SLAB);
        assert!(g.world.aabb_collides(x, base, z));
        assert!(g.world.can_step_up(x, base, z));
        assert!(g.world.supported(x, base + BLOCK / 2, z));
        g.world.set(0, bx, sy, bz, crate::STONE);
        assert!(!g.world.can_step_up(x, base, z));
        // A stair's front low half steps up half a block, then its high half
        // steps up the second half from the raised standing height.
        g.world.set(0, bx, sy, bz, crate::STAIRS_N);
        let z_front = bz * BLOCK + 10; // footprint stays off the +Z high step
        assert!(g.world.can_step_up(x, base, z_front));
        let z_high = bz * BLOCK + 32;
        assert!(g.world.aabb_collides(x, base + BLOCK / 2, z_high));
        assert!(g.world.can_step_up(x, base + BLOCK / 2, z_high));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn fence_collision_blocks_jumping_entities() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("fence");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.flat = true;
        g.start_new_world();
        let (bx, bz) = (8, 8);
        let sy = g.world.surface_y(0, bx, bz);
        g.world.set(0, bx, sy, bz, crate::FENCE);
        let x = bx * BLOCK + 32;
        let z = bz * BLOCK + 32;
        let base = sy * BLOCK;
        // Standing in the fence cell and partway through even a mob's 1.5-block
        // hop both collide; only clearing two full blocks gets over it.
        assert!(g.world.aabb_collides(x, base, z));
        assert!(g.world.aabb_collides(x, base + 100, z));
        assert!(!g.world.aabb_collides(x, base + 2 * BLOCK + 1, z));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_food_is_eaten_manually_only() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("food");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        g.save.player.stock.clear();
        g.save.player.food = 10;
        g.save.player.saturation = 0;
        g.give_item(crate::COOKED_MEAT, 2);
        g.save.player.stock.set_selected(0);
        g.save.player.hotbar_sync();
        // Hungry survival tick no longer auto-eats.
        g.update_survival(false, 0.0);
        assert_eq!(g.save.player.food, 10);
        assert_eq!(g.inv_count(crate::COOKED_MEAT), 2);
        // Holding use with the food in hand eats one (no block target needed).
        g.pick = Pick::NONE;
        g.mouse_prev = [false; 5];
        g.mouse[3] = true;
        g.use_or_place();
        assert_eq!(g.save.player.food, 18);
        assert_eq!(g.inv_count(crate::COOKED_MEAT), 1);
        assert!(g.eat_cool > 0);
        // Too soon: holding use does not chomp the whole stack in one frame.
        g.use_or_place();
        assert_eq!(g.save.player.food, 18);
        assert_eq!(g.inv_count(crate::COOKED_MEAT), 1);
        // After the repeat delay the next one is eaten.
        g.eat_cool = 0;
        g.use_or_place();
        assert_eq!(g.save.player.food, 20);
        assert_eq!(g.inv_count(crate::COOKED_MEAT), 0);
        // Fishing now yields a real raw fish item (2 hunger, 0.4 saturation).
        g.save.player.stock.slots[0] = ItemStack::new(crate::RAW_FISH, 1);
        g.save.player.stock.set_selected(0);
        g.save.player.hotbar_sync();
        g.save.player.food = 10;
        g.save.player.saturation = 0;
        g.eat_cool = 0;
        g.use_or_place();
        assert_eq!(g.save.player.food, 12);
        assert_eq!(g.save.player.saturation, 40);
        assert_eq!(g.inv_count(crate::RAW_FISH), 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_display_scale_and_fullscreen_settings_update_profile() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("display");
        let mut g = Game::new(path.clone()).unwrap();
        // Fresh profile: auto window scale, windowed.
        assert_eq!(g.display_scale, 0);
        assert!(!g.display_fullscreen);
        g.adjust_setting(11, 1);
        assert_eq!(g.display_scale, 1);
        g.adjust_setting(11, 1);
        assert_eq!(g.display_scale, 2);
        g.adjust_setting(11, -1);
        g.adjust_setting(11, -1);
        assert_eq!(g.display_scale, 0);
        g.adjust_setting(11, -1);
        assert_eq!(g.display_scale, 16);
        g.adjust_setting(12, 1);
        assert!(g.display_fullscreen);
        assert_eq!(g.settings.game_bytes[GB_FULLSCREEN], 1);
        g.adjust_setting(12, 1);
        assert!(!g.display_fullscreen);
        g.set_display_scale(6);
        g.set_display_fullscreen(true);
        assert_eq!(g.settings.game_bytes[GB_DISPLAY_SCALE], 6);
        assert_eq!(g.settings.game_bytes[GB_FULLSCREEN], 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_gamepad_calibrates_resting_centre_and_maps_buttons() {
        use crate::sdl::{PadRaw, PAD_BUTTON_A, PAD_BUTTON_B, PAD_BUTTON_DPAD_DOWN};
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("pad");
        let mut g = Game::new(path.clone()).unwrap();
        g.settings.move_deadzone = 60;
        g.settings.look_deadzone = 60;
        // Rest 52 counts off-centre on the left stick: first near-rest sample
        // becomes the calibrated centre, so it reads as no movement.
        let rest = 52i16 * 258;
        let raw = PadRaw {
            connected: true,
            axes: [rest, 0, 0, 0, 0, 0],
            buttons: 0,
        };
        g.update_pad(raw);
        assert!(g.pad_connected);
        assert_eq!(g.pad_move, [0.0, 0.0]);
        // Still inside the 60-count deadzone after calibration.
        let raw_in = PadRaw {
            axes: [rest + 50 * 258, 0, 0, 0, 0, 0],
            ..raw
        };
        g.update_pad(raw_in);
        assert_eq!(g.pad_move, [0.0, 0.0]);
        // Above the deadzone produces movement.
        let raw_push = PadRaw {
            axes: [rest + 70 * 258, 0, 0, 0, 0, 0],
            ..raw
        };
        g.update_pad(raw_push);
        assert!(g.pad_move[0] > 0.05);
        // A button maps to Cross/Enter in the title menu: PLAY GAME opens the
        // worlds list, whose first row is CREATE NEW WORLD; B backs out.
        g.update_pad(PadRaw { buttons: 1 << PAD_BUTTON_A, ..raw });
        assert_eq!(g.screen, Screen::LoadList { from_title: true });
        g.update_pad(PadRaw { buttons: 0, ..raw });
        g.update_pad(PadRaw { buttons: 1 << PAD_BUTTON_A, ..raw });
        assert_eq!(g.screen, Screen::NewWorld);
        g.update_pad(PadRaw { buttons: 0, ..raw });
        g.update_pad(PadRaw { buttons: 1 << PAD_BUTTON_B, ..raw });
        assert_eq!(g.screen, Screen::LoadList { from_title: true });
        g.update_pad(PadRaw { buttons: 0, ..raw });
        g.update_pad(PadRaw { buttons: 1 << PAD_BUTTON_B, ..raw });
        assert_eq!(g.screen, Screen::Title);
        // D-pad down moves the title cursor.
        g.update_pad(PadRaw { buttons: 0, ..raw });
        let before = g.menu_sel;
        g.update_pad(PadRaw { buttons: 1 << PAD_BUTTON_DPAD_DOWN, ..raw });
        assert_eq!(g.menu_sel, (before + 1) % 5);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_slot_tools_are_held_items_with_durability() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("slot-tools");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let _ = &g;
        g.save.player.stock.clear();
        let pick = inventory::tool_item(TOOL_PICK, 2);
        assert_eq!(g.save.player.inv_give(pick, 1), 0);
        g.save.player.stock.set_selected(0);
        g.save.player.hotbar_sync();
        assert_eq!(g.held_item(), pick);
        assert_eq!(g.held_tool(), (TOOL_PICK, 2));
        let mut bare_p = g.save.player.clone();
        bare_p.stock.clear();
        bare_p.hotbar_sync();
        let bare = blocks::break_ticks(&bare_p, crate::STONE, false, true);
        let with_pick = blocks::break_ticks(&g.save.player, crate::STONE, false, true);
        assert!(with_pick < bare, "pick {with_pick} bare {bare}");
        assert!(blocks::can_harvest(&g.save.player, crate::STONE));
        assert!(!blocks::can_harvest(&bare_p, crate::STONE));
        // 131 uses is the stone pickaxe's whole life.
        g.wear_tool(TOOL_PICK, 131);
        assert!(g.save.player.held_stack().is_empty());
        assert_eq!(g.held_item(), AIR);
        assert_eq!(g.toast, "TOOL BROKE");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_chest_slots_store_stacks_and_spill_with_durability() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("slot-chest");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        g.save.player.stock.clear();
        let sword = inventory::tool_item(TOOL_SWORD, 3);
        let st = ItemStack::with_durability(sword, 1, 200);
        g.save.player.stock.slots[0] = st;
        g.save.player.hotbar_sync();
        let bx = crate::world_to_block_x(g.save.player.x) + 2;
        let bz = crate::world_to_block_z(g.save.player.z);
        let by = g.world.surface_y(0, bx, bz);
        g.world.set(0, bx, by, bz, CHEST);
        let mut chest = Chest::blank();
        chest.x = bx;
        chest.y = by;
        chest.z = bz;
        chest.dim = 0;
        g.save.chests.push(chest);
        g.inv.open_idx = 0;
        g.inv.clear_carry();
        g.inv_cross(InvSrc::Stock(0));
        assert_eq!(g.inv.carry, st);
        assert!(g.save.player.stock.slots[0].is_empty());
        g.inv_cross(InvSrc::Chest(0));
        assert!(g.inv.carry.is_empty());
        assert_eq!(g.save.chests[0].slots[0], st);
        // Breaking the chest spills the whole stack with durability intact.
        g.break_block(bx, by, bz);
        assert!(g.save.chests.is_empty());
        assert!(g
            .sim
            .drops
            .iter()
            .any(|d| d.item == sword && d.count == 1 && d.durability == 200));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_offhand_armor_and_overflow_drops_use_real_stacks() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("slot-offhand");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        g.save.player.stock.clear();
        let pick = inventory::tool_item(TOOL_PICK, 1);
        g.save.player.stock.slots[0] = ItemStack::new(pick, 1);
        g.save.player.stock.offhand = ItemStack::new(crate::TORCH, 16);
        g.save.player.hotbar_sync();
        assert!(g.maybe_swap_offhand_for_place());
        assert_eq!(g.held_item(), crate::TORCH);
        assert_eq!(g.save.player.stock.offhand.item, pick);
        g.swap_hand_stacks();
        assert_eq!(g.held_item(), pick);
        assert_eq!(g.save.player.stock.offhand.item, crate::TORCH);

        // Worn armor returns to the pack, or drops when the pack is full.
        let helm = ItemStack::with_durability(crate::armor_item(1, 0), 1, 321);
        g.save.player.stock.armor[0] = helm;
        for i in 0..inventory::INV_SLOTS {
            g.save.player.stock.slots[i] = ItemStack::new(crate::DIRT, 64);
        }
        g.give_item(crate::STONE, 5);
        assert!(g
            .sim
            .drops
            .iter()
            .any(|d| d.item == crate::STONE && d.count == 5));
        assert!(g.inv_take_off_armor_slot(0));
        assert!(g.save.player.stock.armor[0].is_empty());
        assert!(g
            .sim
            .drops
            .iter()
            .any(|d| d.item == crate::armor_item(1, 0) && d.durability == 321));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
    #[test]
    fn placing_a_rail_beside_a_higher_rail_auto_shapes_a_slope() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("railshape");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        let bx = crate::world_to_block_x(g.save.player.x) + 3;
        let bz = crate::world_to_block_z(g.save.player.z) + 3;
        let by = g.world.surface_y(0, bx, bz);
        // High NS rail on a stone support at +Z; the target rail cell is on
        // the flat ground beside it.
        assert!(g.record_set(bx, by, bz + 1, crate::STONE));
        assert!(g.record_set(bx, by + 1, bz + 1, bstate::rail(1)));
        g.pick = Pick {
            hit: true,
            bx,
            by: by - 1,
            bz,
            px: bx,
            py: by,
            pz: bz,
            nx: 0,
            ny: 1,
            nz: 0,
        };
        g.save.player.stock.slots[0] = ItemStack::new(crate::RAIL, 16);
        g.save.player.stock.set_selected(0);
        g.save.player.hotbar_sync();
        g.mouse[3] = true;
        g.mouse_prev[3] = false;
        g.use_or_place();
        assert_eq!(g.world.get(0, bx, by, bz), bstate::rail(3));
        assert_eq!(g.save.player.inv_count(crate::RAIL), 15);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_demos_play_committed_cd_attract() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        if !crate::demo_run::DemoRun::disc_present()
            || crate::demo_run::DemoRun::cd_demo_count() == 0
        {
            return;
        }
        let path = tmp_card("demo-cd");
        let mut g = Game::new(path.clone()).unwrap();
        g.start_demo(crate::demo_run::AttractDemo::Cd(0), false)
            .unwrap();
        assert!(g.demo.playing());
        assert_eq!(g.screen, Screen::World);
        for _ in 0..120 {
            g.advance(1.0 / 60.0);
            if !g.demo.playing() {
                break;
            }
        }
        assert!(g.has_world);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_demo_record_playback_roundtrip_matches_state() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        if !crate::demo_run::DemoRun::disc_present() {
            return;
        }
        let path = tmp_card("demo-rec");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        g.card.format().unwrap();
        g.start_record_flow().unwrap();
        assert!(matches!(g.screen, Screen::DemoBlocks { .. }));
        let chosen = match g.screen {
            Screen::DemoBlocks { chosen, .. } => chosen,
            _ => 1,
        };
        g.confirm_record_blocks(chosen);
        assert!(g.demo.recording());
        assert_eq!(g.screen, Screen::World);
        let start = (g.save.player.x, g.save.player.y, g.save.player.z);
        g.keys.insert(SC_W);
        g.keys.insert(SC_SPACE);
        for _ in 0..30 {
            g.advance(1.0 / 60.0);
        }
        g.keys.remove(&SC_W);
        g.keys.remove(&SC_SPACE);
        for _ in 0..10 {
            g.advance(1.0 / 60.0);
        }
        let end_pos = (g.save.player.x, g.save.player.y, g.save.player.z);
        assert!(start != end_pos, "demo movement should change the player position");
        let frames = g.demo.frames();
        g.finish_recording(true);
        let list = save::demos(&mut g.card);
        assert_eq!(list.count, 1);
        assert!(list.entries[0].valid);
        assert_eq!(list.entries[0].frames, frames);
        let slot = list.entries[0].slot;
        let demo_file = save::read_demo(&mut g.card, slot).unwrap();
        let hdr = crate::demo::parse_file(&demo_file).expect("PC-written demo validates");
        assert_eq!(hdr.layout, crate::layout::current_id());
        assert_eq!(hdr.frame_count, frames);
        assert!(hdr.flags & crate::demo::FLAG_MODAL_FRAMES != 0);
        g.start_demo(crate::demo_run::AttractDemo::Card(slot), false)
            .unwrap();
        assert_eq!(
            (g.save.player.x, g.save.player.y, g.save.player.z),
            start
        );
        for _ in 0..frames {
            g.advance(1.0 / 60.0);
        }
        assert_eq!(
            (g.save.player.x, g.save.player.y, g.save.player.z),
            end_pos
        );
        // Natural end returns to the title; delete the demo from the card.
        g.advance(1.0 / 60.0);
        assert_eq!(g.screen, Screen::Title);
        assert!(save::delete_demo(&mut g.card, slot).is_ok());
        assert_eq!(save::demos(&mut g.card).count, 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_settings_paged_tree_navigates_and_adjusts() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        let path = tmp_card("settings-tree");
        let mut g = Game::new(path.clone()).unwrap();
        g.screen = Screen::Settings { from_title: true };
        g.settings_page = 0;
        g.settings_sel = 0;
        // Enter VIDEO SETTINGS, change brightness, back out to main.
        g.key_settings(SC_RETURN, true);
        assert_eq!(g.settings_page, 1);
        let before = g.settings.brightness;
        g.key_settings(SC_RIGHT, true);
        assert_ne!(g.settings.brightness, before);
        g.key_settings(SC_ESCAPE, true);
        assert_eq!(g.settings_page, 0);
        // Main DONE exits to the title.
        g.settings_sel = 5;
        g.key_settings(SC_RETURN, true);
        assert_eq!(g.screen, Screen::Title);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_demo_pause_menu_record_and_demos_list_flow() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        if !crate::demo_run::DemoRun::disc_present() {
            return;
        }
        let path = tmp_card("demo-menu");
        let mut g = Game::new(path.clone()).unwrap();
        g.new_world.seed_text = "0".into();
        g.new_world.flat = true;
        g.start_new_world();
        g.card.format().unwrap();
        // Pause (Esc) then select RECORD DEMO (row 5).
        g.on_key(SC_ESCAPE, false, false);
        assert_eq!(g.screen, Screen::Pause);
        for _ in 0..5 {
            g.on_key(SC_DOWN, false, false);
        }
        assert_eq!(g.menu_sel, 5);
        g.on_key(SC_RETURN, false, false);
        assert!(matches!(g.screen, Screen::DemoBlocks { .. }));
        // Increase the block budget with the arrow key and start.
        g.on_key(SC_RIGHT, false, false);
        let (chosen, max) = match g.screen {
            Screen::DemoBlocks { chosen, max, .. } => (chosen, max),
            _ => (1, 1),
        };
        assert!(chosen >= 1 && chosen <= max);
        g.on_key(SC_RETURN, false, false);
        assert!(g.demo.recording());
        assert_eq!(g.screen, Screen::World);
        g.keys.insert(SC_W);
        for _ in 0..15 {
            g.advance(1.0 / 60.0);
        }
        g.keys.remove(&SC_W);
        // Pause and choose STOP RECORDING... -> STOP AND SAVE.
        g.on_key(SC_ESCAPE, false, false);
        for _ in 0..5 {
            g.on_key(SC_DOWN, false, false);
        }
        g.on_key(SC_RETURN, false, false);
        assert_eq!(g.screen, Screen::RecordChoice { kind: 0 });
        g.on_key(SC_DOWN, false, false);
        assert_eq!(g.demo_choice_sel, 1);
        g.on_key(SC_RETURN, false, false);
        assert_eq!(g.screen, Screen::Pause);
        assert_eq!(save::demos(&mut g.card).count, 1);
        // LOAD WORLD list -> T opens DEMOS; Enter plays the recorded demo.
        g.open_load_list(false);
        g.on_key(SC_T, false, false);
        assert!(matches!(g.screen, Screen::DemoList { .. }));
        assert_eq!(g.demo_list.len(), 1);
        assert!(g.demo_list[0].valid);
        g.on_key(SC_RETURN, false, false);
        assert!(g.demo.playing());
        assert_eq!(g.screen, Screen::World);
        g.advance(1.0 / 60.0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_demo_legacy_layout_zero_plays_and_restores_layout() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        if !crate::demo_run::DemoRun::disc_present()
            || crate::demo_run::DemoRun::cd_demo_count() < 7
        {
            return;
        }
        let path = tmp_card("demo-layout0");
        let mut g = Game::new(path.clone()).unwrap();
        g.start_demo(crate::demo_run::AttractDemo::Cd(6), false)
            .unwrap();
        assert!(g.demo.playing());
        assert_eq!(crate::layout::current_id(), 0);
        for _ in 0..60 {
            g.advance(1.0 / 60.0);
            if !g.demo.playing() {
                break;
            }
        }
        g.leave_demo_to_title("");
        assert_eq!(g.screen, Screen::Title);
        assert_eq!(crate::layout::current_id(), crate::layout::CURRENT_ID);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn pc_demo_attract_picker_skips_last_choice() {
        let _mode_guard = crate::TEST_MODE_LOCK.lock().unwrap();
        if !crate::demo_run::DemoRun::disc_present()
            || crate::demo_run::DemoRun::cd_demo_count() < 2
        {
            return;
        }
        let path = tmp_card("demo-attract");
        let mut g = Game::new(path.clone()).unwrap();
        let first = g.demo.pick_title_attract(1, &mut g.card).unwrap();
        let second = g.demo.pick_title_attract(2, &mut g.card).unwrap();
        assert_ne!(first, second);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

}

impl Player {
    #[cfg(test)]
    fn wearing_test_marker(&mut self) {
        self.stock.armor[0] = ItemStack::with_durability(
            crate::armor_item(0, 0),
            1,
            crate::ARMOR_DUR[0][0],
        );
    }

}
