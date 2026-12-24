//! Game loop, input, UI and gameplay for the PC port.

use crate::blocks;
use crate::card::CardFile;
use crate::font;
use crate::recipes::{self, RECIPES};
use crate::render::{self, Fb, TileCache};
use crate::world::Pick;
use crate::save::{
    self, Chest, Furnace, Outcome, Player, WorldEntry, WorldSave,
};
use crate::sdl::{Event, SC_0, SC_1, SC_9, SC_A, SC_BACKSPACE, SC_C, SC_D, SC_DOWN, SC_E,
                 SC_ESCAPE, SC_F3, SC_G, SC_H, SC_LEFT, SC_Q, SC_R, SC_RETURN, SC_RIGHT, SC_S,
                 SC_SPACE, SC_TAB, SC_U, SC_UP, SC_V, SC_W};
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

const VOXIDE_ACTIONS: ActionMap<5> = ActionMap::new([
    ActionBinding::new(button::UP, 0),
    ActionBinding::new(button::DOWN, 0),
    ActionBinding::new(button::LEFT, 0),
    ActionBinding::new(button::RIGHT, 0),
    ActionBinding::new(button::CIRCLE, 0),
]);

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
    pub inv_sel: usize,
    pub chest_sel: usize,
    pub chest_in_chest: bool,
    pub settings_sel: usize,
    pub pick: Pick,
    pub keys: std::collections::HashSet<i32>,
    pub mouse: [bool; 5],
    pub mouse_dx: i32,
    pub mouse_dy: i32,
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
            inv_sel: 0,
            chest_sel: 0,
            chest_in_chest: true,
            settings_sel: 0,
            pick: Pick::NONE,
            keys: std::collections::HashSet::new(),
            mouse: [false; 5],
            mouse_dx: 0,
            mouse_dy: 0,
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
        };
        g.audio.mixer.set_volume(g.settings.sfx_volume as i32);
        Ok(g)
    }

    pub fn wants_mouse_capture(&self) -> bool {
        self.screen == Screen::World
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
            match ev {
                Event::Quit => self.quit = true,
                Event::Key { sc, down, shift, ctrl } => {
                    if *down {
                        let fresh = self.keys.insert(*sc);
                        if fresh && self.screen == Screen::World {
                            self.key_world_edge(*sc);
                        }
                        self.on_key(*sc, *shift, *ctrl);
                    } else {
                        self.keys.remove(sc);
                    }
                }
                Event::Text(c) => self.on_text(*c),
                Event::MouseMove { dx, dy, .. } => {
                    if self.screen == Screen::World {
                        self.look_mouse(*dx, *dy);
                    }
                }
                Event::MouseButton { button, down } => {
                    if (*button as usize) < self.mouse.len() {
                        self.mouse[*button as usize] = *down;
                    }
                }
                Event::Wheel { y } => {
                    if self.screen == Screen::World {
                        let cur = self.save.player.hotbar_sel as i32;
                        let n = HOTBAR_VIS as i32;
                        let ns = (cur - y.signum()).rem_euclid(n) as usize;
                        self.select_hotbar(ns);
                    }
                }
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
            self.save.player.hotbar_sel = idx;
            self.save.player.hotbar_sync();
        }
    }

    fn on_key(&mut self, sc: i32, shift: bool, _ctrl: bool) {
        match self.screen {
            Screen::Title => self.key_title(sc),
            Screen::LoadList { from_title } => self.key_load_list(sc, from_title),
            Screen::NewWorld => self.key_new_world(sc),
            Screen::Settings { from_title } => self.key_settings(sc, from_title),
            Screen::Controls | Screen::Credits => {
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
        }
    }

    fn on_text(&mut self, c: char) {
        match self.screen {
            Screen::NewWorld => {
                if self.new_world.sel == 3 {
                    if c.is_ascii_digit() || (c == '-' && self.new_world.seed_text.is_empty()) {
                        if self.new_world.seed_text.len() < 11 {
                            self.new_world.seed_text.push(c);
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
        let items = 6;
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
                    self.new_world = NewWorldOpts::default();
                    self.screen = Screen::NewWorld;
                }
                1 => {
                    self.open_load_list(true);
                }
                2 => {
                    self.settings_sel = 0;
                    self.settings_msg.clear();
                    self.screen = Screen::Settings { from_title: true };
                }
                3 => self.screen = Screen::Controls,
                4 => self.screen = Screen::Credits,
                _ => self.quit = true,
            }
        } else if sc == SC_ESCAPE {
            self.quit = true;
        }
    }

    fn key_new_world(&mut self, sc: i32) {
        match sc {
            SC_UP | SC_W => {
                self.new_world.sel = (self.new_world.sel + 3) % 4;
                self.audio.play(self.audio.click());
            }
            SC_DOWN | SC_S => {
                self.new_world.sel = (self.new_world.sel + 1) % 4;
                self.audio.play(self.audio.click());
            }
            SC_LEFT | SC_A | SC_RIGHT | SC_D => {
                let left = sc == SC_LEFT || sc == SC_A;
                match self.new_world.sel {
                    0 => self.new_world.creative = !self.new_world.creative,
                    1 => {
                        // Cycle NORMAL -> FLAT -> SKY ISLANDS -> NORMAL.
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
                    2 => self.new_world.peaceful = !self.new_world.peaceful,
                    _ => {}
                }
                self.audio.play(self.audio.click());
            }
            SC_BACKSPACE => {
                if self.new_world.sel == 3 {
                    self.new_world.seed_text.pop();
                }
            }
            SC_RETURN | SC_SPACE => {
                if self.new_world.sel == 3 && self.new_world.seed_text.is_empty() {
                    // Enter on an empty seed row starts the world.
                }
                self.audio.play(self.audio.confirm());
                self.start_new_world();
            }
            SC_ESCAPE => {
                self.audio.play(self.audio.click());
                self.screen = Screen::Title;
            }
            _ => {}
        }
    }

    fn key_load_list(&mut self, sc: i32, from_title: bool) {
        let n = self.load_entries.len();
        if sc == SC_UP || sc == SC_W {
            if n > 0 {
                self.load_sel = (self.load_sel + n - 1) % n;
            }
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            if n > 0 {
                self.load_sel = (self.load_sel + 1) % n;
            }
            self.audio.play(self.audio.click());
        } else if sc == SC_RETURN || sc == SC_SPACE {
            if n > 0 {
                let slot = self.load_entries[self.load_sel].slot;
                self.audio.play(self.audio.confirm());
                match self.load_slot(slot) {
                    Ok(()) => {
                        self.load_error = None;
                    }
                    Err(e) => {
                        self.load_error = Some(e.to_string());
                    }
                }
            }
        } else if sc == SC_ESCAPE {
            self.audio.play(self.audio.click());
            self.load_error = None;
            self.screen = if from_title {
                Screen::Title
            } else {
                Screen::Pause
            };
        }
    }

    fn key_pause(&mut self, sc: i32) {
        let items = 7;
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
        } else if sc == SC_ESCAPE {
            self.load_armed = false;
            self.audio.play(self.audio.click());
            self.screen = Screen::World;
        } else if sc == SC_RETURN || sc == SC_SPACE {
            if (self.menu_sel == 2 || self.menu_sel == 6) && self.dirty && !self.load_armed {
                self.load_armed = true;
                self.save_msg = "UNSAVED CHANGES - PRESS ENTER AGAIN".into();
                self.audio.play(self.audio.click());
                return;
            }
            self.audio.play(self.audio.confirm());
            match self.menu_sel {
                0 => {
                    self.screen = Screen::World;
                }
                1 => {
                    self.save_current(false);
                }
                2 => {
                    self.open_load_list(false);
                }
                3 => {
                    self.settings_sel = 0;
                    self.settings_msg.clear();
                    self.screen = Screen::Settings { from_title: false };
                }
                4 => self.screen = Screen::Controls,
                5 => {
                    if self.save_current(false) {
                        self.screen = Screen::Title;
                        self.menu_sel = 0;
                        self.music.enter_title(&mut self.audio, self.music_clock);
                    }
                }
                _ => self.exit_to_desktop = true,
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
            self.select_hotbar((sc - SC_1) as usize);
            return;
        }
        if sc == SC_0 {
            self.select_hotbar(8);
        }
    }

    fn key_inventory(&mut self, sc: i32, shift: bool) {
        let cols = self.visible_recipes();
        let n = cols.len();
        match sc {
            SC_ESCAPE | SC_E => {
                self.audio.play(self.audio.click());
                self.screen = Screen::World;
            }
            SC_TAB | SC_W | SC_UP => {
                if sc == SC_TAB {
                    self.craft.tab = (self.craft.tab + 1) % 4;
                    self.craft.sel = 0;
                    self.craft.scroll = 0;
                } else if n > 0 {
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
                        self.toast = format!("CRAFTED {}", RECIPES[ri].label);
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
            SC_V => {
                self.cycle_weapon();
                self.dirty = true;
                self.audio.play(self.audio.click());
            }
            SC_H => {
                self.swap_offhand();
                self.dirty = true;
                self.audio.play(self.audio.click());
            }
            SC_U => {
                if self.take_off_armor() {
                    self.dirty = true;
                    self.audio.play(self.audio.confirm());
                    self.toast = "ARMOR REMOVED".into();
                }
                self.toast_t = 100;
            }
            SC_R => {
                self.sort_hotbar();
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
        let chest_kinds = self.chest_nonzero(idx);
        let n_chest = chest_kinds.len();
        let n_inv = HOTBAR_VIS;
        match sc {
            SC_ESCAPE | SC_E => {
                self.audio.play(self.audio.click());
                self.screen = Screen::World;
            }
            SC_TAB => {
                self.chest_in_chest = !self.chest_in_chest;
                self.chest_sel = 0;
                self.audio.play(self.audio.click());
            }
            SC_UP | SC_W => {
                let n = if self.chest_in_chest { n_chest } else { n_inv };
                if n > 0 {
                    self.chest_sel = (self.chest_sel + n - 1) % n;
                }
                self.audio.play(self.audio.click());
            }
            SC_DOWN | SC_S => {
                let n = if self.chest_in_chest { n_chest } else { n_inv };
                if n > 0 {
                    self.chest_sel = (self.chest_sel + 1) % n;
                }
                self.audio.play(self.audio.click());
            }
            SC_RETURN | SC_SPACE => {
                let shift_all = self.key_held(sdl::SC_LSHIFT) || self.key_held(sdl::SC_RSHIFT);
                if self.chest_in_chest {
                    if shift_all {
                        let mut moved = 0u16;
                        for k in 0..BLOCK_KINDS {
                            let count = self.save.chests[idx].inv[k];
                            if count > 0 && self.save.player.inv[k] < u16::MAX {
                                self.save.chests[idx].inv[k] = 0;
                                self.save.player.inv_give(k as u8, count);
                                moved = moved.saturating_add(count);
                            }
                        }
                        if moved > 0 {
                            self.dirty = true;
                            self.audio.play(self.audio.break_snd());
                            self.toast = format!("TOOK {} ITEMS", moved);
                            self.toast_t = 90;
                        }
                    } else if let Some(&kind) = chest_kinds.get(self.chest_sel) {
                        let count = self.save.chests[idx].inv[kind as usize];
                        if count > 0 && self.save.player.inv[kind as usize] < u16::MAX {
                            self.save.chests[idx].inv[kind as usize] = 0;
                            self.save.player.inv_give(kind, count);
                            self.dirty = true;
                            self.audio.play(self.audio.break_snd());
                            self.toast = format!("TOOK {} {}", count, blocks::block_name(kind));
                            self.toast_t = 90;
                        }
                    }
                } else if shift_all {
                    let mut moved = 0u16;
                    for j in 0..HOTBAR_VIS {
                        let item = self.save.player.hotbar[j];
                        if item == AIR {
                            continue;
                        }
                        let move_n = self.save.player.inv[item as usize];
                        if move_n == 0 {
                            continue;
                        }
                        let cur = self.save.chests[idx].inv[item as usize];
                        if cur as u32 + move_n as u32 <= u16::MAX as u32 {
                            self.save.chests[idx].inv[item as usize] = cur + move_n;
                            if !mode::creative() {
                                self.save.player.inv[item as usize] = 0;
                            }
                            moved = moved.saturating_add(move_n);
                        }
                    }
                    if moved > 0 {
                        self.save.player.hotbar_sync();
                        self.dirty = true;
                        self.audio.play(self.audio.place_snd());
                        self.toast = format!("PUT {} ITEMS", moved);
                        self.toast_t = 90;
                    }
                } else {
                    let s = self.save.player.hotbar_sel;
                    let item = self.save.player.hotbar[s];
                    if item != AIR && self.save.player.inv[item as usize] > 0 {
                        let move_n = self.save.player.inv[item as usize];
                        let cur = self.save.chests[idx].inv[item as usize];
                        if cur as u32 + move_n as u32 <= u16::MAX as u32 {
                            self.save.chests[idx].inv[item as usize] = cur + move_n;
                            if !mode::creative() {
                                self.save.player.inv[item as usize] = 0;
                            }
                            self.save.player.hotbar_sync();
                            self.dirty = true;
                            self.audio.play(self.audio.place_snd());
                            self.toast = format!("PUT {} {}", move_n, blocks::block_name(item));
                            self.toast_t = 90;
                        }
                    }
                }
                let n = if self.chest_in_chest {
                    self.chest_nonzero(idx).len()
                } else {
                    n_inv
                };
                if self.chest_sel >= n && n > 0 {
                    self.chest_sel = n - 1;
                }
            }
            _ => {}
        }
    }

    fn chest_nonzero(&self, idx: usize) -> Vec<u8> {
        let mut v = Vec::new();
        if let Some(c) = self.save.chests.get(idx) {
            for k in 0..BLOCK_KINDS {
                if c.inv[k] != 0 {
                    v.push(k as u8);
                }
            }
        }
        v
    }

    fn key_furnace(&mut self, sc: i32) {
        let idx = match self.screen {
            Screen::Furnace(i) => i,
            _ => return,
        };
        match sc {
            SC_ESCAPE | SC_E => {
                self.audio.play(self.audio.click());
                self.screen = Screen::World;
            }
            SC_RETURN | SC_SPACE => {
                let sel = self.save.player.selected;
                let shift_all = self.key_held(sdl::SC_LSHIFT) || self.key_held(sdl::SC_RSHIFT);
                let f = &mut self.save.furnaces[idx];
                if f.output_n > 0 && f.output != AIR {
                    let out = f.output;
                    let n = f.output_n;
                    self.save.player.inv_give(out, n);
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
                    f.output = AIR;
                    f.output_n = 0;
                    self.dirty = true;
                    self.audio.play(self.audio.confirm());
                } else if sel != AIR && self.save.player.inv[sel as usize] > 0 {
                    let smelt = furnace_smelt_result(sel) != AIR;
                    let fuel = furnace_fuel_smelts(sel) > 0;
                    if smelt && (f.input == AIR || f.input == sel) && f.input_n < 64 {
                        let want = if shift_all {
                            self.save.player.inv[sel as usize]
                        } else {
                            1
                        };
                        let n = want.min(64 - f.input_n);
                        for _ in 0..n {
                            self.save.player.inv_take(sel);
                        }
                        f.input = sel;
                        f.input_n += n;
                        self.save.player.hotbar_sync();
                        if n > 0 {
                            self.dirty = true;
                            self.audio.play(self.audio.place_snd());
                        }
                    } else if fuel {
                        let add = furnace_fuel_smelts(sel);
                        let want = if shift_all {
                            self.save.player.inv[sel as usize].min(64)
                        } else {
                            1
                        };
                        let mut done = 0;
                        while done < want && f.fuel <= u16::MAX - add {
                            f.fuel += add;
                            self.save.player.inv_take(sel);
                            done += 1;
                        }
                        if done > 0 {
                            self.save.player.hotbar_sync();
                            self.dirty = true;
                            self.audio.play(self.audio.place_snd());
                        }
                    } else {
                        self.toast = "NOT SMELTABLE / NOT FUEL".into();
                        self.toast_t = 90;
                    }
                }
            }
            _ => {}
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
    const SETTINGS_ROWS: usize = 13;
    fn key_settings(&mut self, sc: i32, from_title: bool) {
        let n = Self::SETTINGS_ROWS;
        if sc == SC_UP || sc == SC_W {
            self.settings_sel = (self.settings_sel + n - 1) % n;
            self.audio.play(self.audio.click());
        } else if sc == SC_DOWN || sc == SC_S {
            self.settings_sel = (self.settings_sel + 1) % n;
            self.audio.play(self.audio.click());
        } else if sc == SC_LEFT || sc == SC_A || sc == SC_RIGHT || sc == SC_D {
            let dir: i8 = if sc == SC_LEFT || sc == SC_A { -1 } else { 1 };
            self.adjust_setting(self.settings_sel, dir);
            self.audio.play(self.audio.click());
        } else if sc == SC_RETURN || sc == SC_SPACE {
            match self.settings_sel {
                11 => {
                    self.save_settings(false);
                    self.audio.play(self.audio.confirm());
                }
                12 => {
                    self.audio.play(self.audio.click());
                    self.screen = if from_title {
                        Screen::Title
                    } else {
                        Screen::Pause
                    };
                }
                _ => {
                    self.adjust_setting(self.settings_sel, 1);
                    self.audio.play(self.audio.click());
                }
            }
        } else if sc == SC_ESCAPE {
            self.audio.play(self.audio.click());
            self.screen = if from_title {
                Screen::Title
            } else {
                Screen::Pause
            };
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
        self.load_entries = save::worlds(&mut self.card);
        self.load_sel = self
            .cur_slot
            .and_then(|slot| self.load_entries.iter().position(|e| e.slot == slot))
            .unwrap_or(0);
        self.load_error = None;
        self.load_armed = false;
        self.screen = Screen::LoadList { from_title };
    }

    fn reset_runtime_pos(&mut self) {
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
        // Refresh save fields from runtime state.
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
        for i in 0..RECIPES.len() {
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
        let r = RECIPES[ri];
        for k in 0..r.n_in as usize {
            self.save.player.inv[r.in_item[k] as usize] -= r.in_qty[k];
        }
        if recipes::is_tool_recipe(r.out) {
            let tier = r.out_qty as u8;
            match r.out {
                crate::CRAFT_PICK => {
                    self.save.player.pick = tier.max(self.save.player.pick.min(4));
                    // PS tiers are strictly upgraded by recipe availability; set tier.
                    self.save.player.pick = tier;
                    self.save.player.tool_dur[0] = TOOL_DUR[tier as usize];
                }
                crate::CRAFT_AXE => {
                    self.save.player.axe = tier;
                    self.save.player.tool_dur[1] = TOOL_DUR[tier as usize];
                }
                crate::CRAFT_SHOVEL => {
                    self.save.player.shovel = tier;
                    self.save.player.tool_dur[2] = TOOL_DUR[tier as usize];
                }
                _ => {
                    self.save.player.sword = tier;
                    self.save.player.tool_dur[3] = TOOL_DUR[tier as usize];
                    if self.save.player.weapon == TOOL_NONE {
                        self.save.player.weapon = TOOL_SWORD;
                    }
                }
            }
        } else if (crate::CRAFT_HELMET..=crate::CRAFT_BOOTS).contains(&r.out) {
            let slot = (r.out - crate::CRAFT_HELMET) as usize;
            let tier = r.out_qty as usize - 1;
            self.save
                .player
                .inv_give(crate::armor_item(tier, slot), r.out_qty.min(1) as u16);
        } else {
            self.save.player.inv_give(r.out, r.out_qty);
        }
        self.save.player.hotbar_sync();
        true
    }

    fn drop_selected(&mut self) {
        let sel = self.save.player.selected;
        if sel == AIR {
            return;
        }
        if !mode::creative() && self.save.player.inv[sel as usize] > 0 {
            self.save.player.inv[sel as usize] -= 1;
            self.save.player.hotbar_sync();
            let (fx, fy, fz) = self.camera_forward_q12();
            let p = &self.save.player;
            self.sim.spawn_drop(
                p.x + fx / 2,
                p.y + EYE_HEIGHT,
                p.z + fz / 2,
                sel,
                1,
                self.game_tick as u32,
            );
            let _ = (fy,);
            self.toast = format!("DROPPED {}", blocks::block_name(sel));
            self.toast_t = 70;
            self.dirty = true;
        }
    }

    fn drop_selected_stack(&mut self) {
        let sel = self.save.player.selected;
        if sel == AIR || mode::creative() {
            return;
        }
        let n = self.save.player.inv[sel as usize];
        if n == 0 {
            return;
        }
        self.save.player.inv[sel as usize] = 0;
        self.save.player.hotbar_sync();
        let (fx, fy, fz) = self.camera_forward_q12();
        let p = &self.save.player;
        self.sim.spawn_drop(
            p.x + fx / 2,
            p.y + EYE_HEIGHT,
            p.z + fz / 2,
            sel,
            n,
            self.game_tick as u32,
        );
        let _ = (fy,);
        self.toast = format!("DROPPED {} x{}", blocks::block_name(sel), n);
        self.toast_t = 70;
        self.dirty = true;
    }

    /// Quick sort the hotbar by item name, keeping the selected item selected.
    fn sort_hotbar(&mut self) {
        let p = &mut self.save.player;
        let sel_item = p.hotbar[p.hotbar_sel];
        for a in 0..HOTBAR_VIS {
            for b in (a + 1)..HOTBAR_VIS {
                let ka = p.hotbar[a];
                let kb = p.hotbar[b];
                let swap = if ka == AIR {
                    kb != AIR
                } else if kb == AIR {
                    false
                } else {
                    blocks::block_name(kb).as_bytes() < blocks::block_name(ka).as_bytes()
                };
                if swap {
                    p.hotbar[a] = kb;
                    p.hotbar[b] = ka;
                }
            }
        }
        if sel_item != AIR {
            if let Some(i) = p.hotbar.iter().position(|&s| s == sel_item) {
                p.hotbar_sel = i;
            }
        }
        p.hotbar_sync();
        self.dirty = true;
        self.audio.play(self.audio.click());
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
            if self.save.player.inv[item as usize] == 0 {
                self.save.player.inv[item as usize] = 64;
            }
        } else if self.save.player.inv[item as usize] == 0 {
            self.audio.play(self.audio.click());
            return;
        }
        if let Some(j) = self.save.player.hotbar.iter().position(|&s| s == item) {
            self.select_hotbar(j);
        } else {
            let s = self.save.player.hotbar_sel;
            self.save.player.hotbar[s] = item;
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
        if self.toast_t > 0 {
            self.toast_t -= 1;
            if self.toast_t == 0 {
                self.toast.clear();
            }
        }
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
            );
        if self.music.pick_due(self.music_clock) {
            self.music.start(&mut self.audio, self.music_clock, menu);
        }
        self.music.tick(&mut self.audio, self.music_clock);
        if self.screen != Screen::World && self.screen != Screen::Jukebox {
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

    fn key_held(&self, sc: i32) -> bool {
        self.keys.contains(&sc)
    }

    fn tick_world(&mut self) {
        self.game_tick += 1;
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
        let fwd = (self.key_held(SC_W) as i32 - self.key_held(SC_S) as i32) as f32;
        let strafe = (self.key_held(SC_D) as i32 - self.key_held(SC_A) as i32) as f32;
        let flags = self.settings.game_flags();
        let sneak_held = self.key_held(sdl::SC_LSHIFT) || self.key_held(sdl::SC_RSHIFT);
        let sneak = if flags & (1 << 6) != 0 {
            self.sneak_latched
        } else {
            self.sneak_latched = false;
            sneak_held
        };
        self.save.player.sneaking = sneak && !self.save.player.fly;
        let ctrl_sprint = self.key_held(sdl::SC_LCTRL) || self.key_held(sdl::SC_RCTRL);
        if flags & (1 << 5) == 0 {
            self.sprint_latched = false;
        }
        // double-tap forward sprint
        let fwd_down = fwd > 0.5;
        if fwd_down && !self.was_fwd {
            self.sprint_tap = 16;
        }
        self.was_fwd = fwd_down;
        if self.sprint_tap > 0 {
            self.sprint_tap -= 1;
        }
        let latch = if flags & (1 << 5) != 0 {
            self.sprint_latched
        } else {
            ctrl_sprint
        };
        let mut sprint = latch || (fwd_down && self.sprint_tap > 0 && false);
        if !fwd_down {
            sprint = false;
        }
        if self.save.player.food <= 6 && !mode::creative() {
            sprint = false;
        }
        self.save.player.sprinting = sprint;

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
        let move_dist = ((self.xf - old_x).powi(2) + (self.zf - old_z).powi(2)).sqrt();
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
        let space = self.key_held(SC_SPACE);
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

        // Update camera pick.
        let cam = render::Camera::from_player(&self.save.player);
        let (fx, fy, fz) = cam.forward();
        self.pick = self
            .world
            .raycast(
                self.save.player.x,
                self.save.player.y + EYE_HEIGHT,
                self.save.player.z,
                fx,
                fy,
                fz,
                4.5 * BLOCK as f32,
            )
            .unwrap_or(Pick::NONE);
        let middle_pressed = self.mouse[2] && !self.mouse_prev[2];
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
        let mob_target = crate::mob::ray_pick(
            self.save.player.x,
            self.save.player.y + EYE_HEIGHT,
            self.save.player.z,
            dxq,
            dyq,
            dzq,
            (4.5 * BLOCK as f32) as i32,
        );
        let left_pressed = self.mouse[1] && !self.mouse_prev[1];
        let right_pressed = self.mouse[3] && !self.mouse_prev[3];
        let right_down = self.mouse[3];
        self.save.player.attack_t = self.save.player.attack_t.saturating_add(1);
        if self.bow_kick > 0 {
            self.bow_kick -= 1;
        }

        let bow_sel = self.save.player.selected == crate::BOW;
        if bow_sel || crate::bow::drawing() {
            let arrows = self.save.player.inv[crate::ARROW as usize] > 0 || mode::creative();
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
                    let w = self.save.player.weapon;
                    if w != TOOL_NONE {
                        self.wear_tool(w, 1);
                    } else if self.save.player.sword > 0 {
                        self.wear_tool(TOOL_SWORD, 1);
                    }
                    self.save.player.hotbar_sync();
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
        if self.mouse[1] && mob_target.is_none() && self.pick.hit && self.mine_cool == 0 {
            self.tick_mining();
        } else {
            self.mine_progress = 0;
            self.mine_target = (i32::MIN, i32::MIN, i32::MIN);
        }
        if right_down && !bow_sel && !crate::bow::drawing() && self.place_cool == 0 && self.screen == Screen::World {
            self.use_or_place();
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

        // Hotbar selected item might run out (e.g. dropped item use).
        if self.save.player.selected != AIR
            && !mode::creative()
            && self.save.player.inv[self.save.player.selected as usize] == 0
        {
            self.save.player.hotbar_sync();
        }
        // Fishing line countdown.
        if self.save.player.selected == crate::FISHING_ROD {
            if self.fish_t > 0 {
                self.fish_t -= 1;
                if self.fish_t == 0 {
                    self.save.player.food_items += 1;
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
                let inv = self.save.chests[i].inv;
                for kk in 0..BLOCK_KINDS {
                    if inv[kk] > 0 {
                        drop(kk as u8, inv[kk], 10 + kk as u32);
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
        }
        self.world.set(dim, x, y, z, AIR);
        let _ = self.record_edit(dim, x, y, z, AIR);
        self.sim.note_block(x, y, z, AIR);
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
            if class != TOOL_NONE {
                let tier = blocks::tool_tier(&self.save.player, class);
                if tier > 0 {
                    let slot = match class {
                        crate::TOOL_PICK => 0,
                        crate::TOOL_AXE => 1,
                        crate::TOOL_SHOVEL => 2,
                        _ => 3,
                    };
                    let d = &mut self.save.player.tool_dur[slot];
                    if *d == 0 || *d > TOOL_DUR[tier as usize] {
                        *d = TOOL_DUR[tier as usize];
                    }
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        match class {
                            crate::TOOL_PICK => self.save.player.pick = 0,
                            crate::TOOL_AXE => self.save.player.axe = 0,
                            crate::TOOL_SHOVEL => self.save.player.shovel = 0,
                            _ => self.save.player.sword = 0,
                        }
                        self.toast = "TOOL BROKE".into();
                        self.toast_t = 100;
                    }
                }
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
        if self.mouse[3] && !self.mouse_prev[3] {
            if let Some(t) = mob_target {
                let item = self.save.player.selected;
                let wheat = self.save.player.inv[crate::WHEAT_ITEM as usize];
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
                        self.save.player.inv_give(crate::IRON_ORE, 1);
                        self.save.player.hotbar_sync();
                        self.toast = "TRADED".into();
                        self.toast_t = 100;
                        self.audio.play(self.audio.confirm());
                        return;
                    }
                    crate::mob::Interact::None => {}
                }
                if item != AIR
                    && (self.save.player.inv[item as usize] > 0 || mode::creative())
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
                    self.chest_sel = 0;
                    self.chest_in_chest = true;
                    self.screen = Screen::Chest(idx);
                    self.audio.play(12);
                }
                return;
            }
            FURNACE => {
                if let Some(idx) = self.find_or_add_furnace(pick.bx, pick.by, pick.bz) {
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
        let item = self.save.player.selected;
        if item == AIR {
            return;
        }
        if mode::creative() {
            // Creative places without consuming.
        } else if self.save.player.inv[item as usize] == 0 {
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
                    self.save.player.inv_give(crate::BUCKET, 1);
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
                    self.save.player.inv_give(filled, 1);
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
            if self.save.player.inv[item as usize] > 0 {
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
        if matches!(item, crate::RAW_MEAT | crate::COOKED_MEAT | crate::BREAD) {
            if self.save.player.food < MAX_FOOD && self.save.player.inv[item as usize] > 0 {
                if !mode::creative() {
                    self.save.player.inv_take(item);
                }
                match item {
                    crate::COOKED_MEAT => eat_player(&mut self.save.player, 8, 1280),
                    crate::BREAD => eat_player(&mut self.save.player, 5, 600),
                    _ => eat_player(&mut self.save.player, 3, 180),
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
                && self.save.player.inv[crate::BONEMEAL as usize] > 0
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
        ) || (item >= crate::ARMOR0 && item < crate::ARMOR0 + crate::ARMOR_KINDS);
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
                    inv: [0; BLOCK_KINDS],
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
            inv: [0; BLOCK_KINDS],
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
        let class = if p.weapon != TOOL_NONE {
            p.weapon
        } else if p.sword > 0 {
            TOOL_SWORD
        } else {
            TOOL_NONE
        };
        let tier = match class {
            crate::TOOL_SWORD => p.sword,
            crate::TOOL_AXE => p.axe,
            TOOL_PICK => p.pick,
            crate::TOOL_SHOVEL => p.shovel,
            _ => 0,
        } as i32;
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
        if mode::creative() {
            return;
        }
        for k in 0..3 {
            let (it, max) = crate::ITEM_DUR[k];
            if it == item {
                let broke;
                {
                    let d = &mut self.save.player.item_dur[k];
                    if *d == 0 || *d > max {
                        *d = max;
                    }
                    *d = d.saturating_sub(1);
                    broke = *d == 0;
                    if broke {
                        *d = max;
                    }
                }
                if broke {
                    self.save.player.inv_take(item);
                    self.toast = "ITEM BROKE".into();
                    self.toast_t = 100;
                    self.audio.play(7);
                } else if self.save.player.item_dur[k] <= 2 {
                    self.toast = "ITEM ALMOST BROKEN".into();
                    self.toast_t = 100;
                }
                return;
            }
        }
    }

    fn wear_tool(&mut self, class: u8, uses: u16) {
        if mode::creative() || class == TOOL_NONE {
            return;
        }
        let tier = blocks::tool_tier(&self.save.player, class);
        if tier == 0 {
            return;
        }
        let slot = match class {
            TOOL_PICK => 0,
            crate::TOOL_AXE => 1,
            crate::TOOL_SHOVEL => 2,
            _ => 3,
        };
        let max = TOOL_DUR[tier as usize];
        let d = &mut self.save.player.tool_dur[slot];
        if *d == 0 || *d > max {
            *d = max;
        }
        let before = *d;
        *d = d.saturating_sub(uses);
        if *d == 0 {
            match class {
                TOOL_PICK => self.save.player.pick = 0,
                crate::TOOL_AXE => self.save.player.axe = 0,
                crate::TOOL_SHOVEL => self.save.player.shovel = 0,
                _ => self.save.player.sword = 0,
            }
            self.toast = "TOOL BROKE".into();
            self.toast_t = 100;
            self.audio.play(7);
        } else {
            let warn = (max / 10).max(4);
            if before > warn && *d <= warn {
                self.toast = "TOOL ALMOST BROKEN".into();
                self.toast_t = 100;
            }
        }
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
        // Auto-eat carried food, best first.
        if p.food <= MAX_FOOD - 8 && p.inv[crate::COOKED_MEAT as usize] > 0 {
            p.inv[crate::COOKED_MEAT as usize] -= 1;
            eat_player(p, 8, 1280);
        } else if p.food <= MAX_FOOD - 5 && p.inv[crate::BREAD as usize] > 0 {
            p.inv[crate::BREAD as usize] -= 1;
            eat_player(p, 5, 600);
        } else if p.food <= MAX_FOOD - 3 && p.inv[crate::RAW_MEAT as usize] > 0 {
            p.inv[crate::RAW_MEAT as usize] -= 1;
            eat_player(p, 3, 180);
        } else if p.food <= MAX_FOOD - 2 && p.food_items > 0 {
            eat_player(p, 2, 40);
            p.food_items -= 1;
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
                    self.audio.play(self.audio.confirm());
                } else {
                    self.audio.play(self.audio.click());
                }
            }
            SC_Q => {
                let now = self.music_clock;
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

    fn equip_best_armor(&mut self) -> bool {
        let mut changed = false;
        for slot in 0..4usize {
            let cur_tier = self.save.player.worn[slot]
                .checked_sub(0)
                .and_then(crate::armor_piece)
                .map(|(t, _)| t);
            let mut best: Option<(usize, usize)> = None;
            for item in crate::ARMOR0..crate::ARMOR0 + crate::ARMOR_KINDS {
                if self.save.player.inv[item as usize] > 0 {
                    if let Some((t, s)) = crate::armor_piece(item) {
                        if s == slot && cur_tier.map_or(true, |c| t > c) {
                            if best.map_or(true, |(bt, _)| t > bt) {
                                best = Some((t, item as usize));
                            }
                        }
                    }
                }
            }
            if let Some((tier, item)) = best {
                let kind = (item as u8 - crate::ARMOR0) as usize;
                let old = self.save.player.worn[slot];
                if old != AIR {
                    self.save.player.inv_give(old, 1);
                    if let Some((ot, _)) = crate::armor_piece(old) {
                        self.save.player.spare[ot * 4 + slot] = self.save.player.armor_dur[slot];
                    }
                }
                self.save.player.inv_take(item as u8);
                self.save.player.worn[slot] = item as u8;
                self.save.player.armor_dur[slot] = if self.save.player.spare[kind] > 0 {
                    self.save.player.spare[kind]
                } else {
                    crate::ARMOR_DUR[tier][slot]
                };
                self.save.player.spare[kind] = 0;
                changed = true;
            }
        }
        if changed {
            self.save.player.hotbar_sync();
        }
        changed
    }

    fn take_off_armor(&mut self) -> bool {
        let mut changed = false;
        for slot in 0..4 {
            let w = self.save.player.worn[slot];
            if w != AIR {
                if let Some((t, _)) = crate::armor_piece(w) {
                    self.save.player.spare[t * 4 + slot] = self.save.player.armor_dur[slot];
                }
                self.save.player.inv_give(w, 1);
                self.save.player.worn[slot] = AIR;
                self.save.player.armor_dur[slot] = 0;
                changed = true;
            }
        }
        if changed {
            self.save.player.hotbar_sync();
        }
        changed
    }

    fn cycle_weapon(&mut self) {
        let classes = [TOOL_SWORD, crate::TOOL_AXE, TOOL_PICK, crate::TOOL_SHOVEL, TOOL_NONE];
        let cur = self.save.player.weapon;
        let start = classes.iter().position(|&c| c == cur).unwrap_or(0);
        for k in 1..=classes.len() {
            let c = classes[(start + k) % classes.len()];
            let ok = c == TOOL_NONE || blocks::tool_tier(&self.save.player, c) > 0;
            if ok {
                self.save.player.weapon = c;
                self.toast = if c == TOOL_NONE {
                    "WEAPON: NONE".into()
                } else {
                    format!("WEAPON: {}", blocks::block_name(c))
                };
                self.toast_t = 90;
                return;
            }
        }
    }

    fn swap_offhand(&mut self) {
        let old = self.save.player.offhand;
        if old != AIR {
            self.save.player.inv_give(old, 1);
            self.save.player.offhand = AIR;
        }
        let sel = self.save.player.selected;
        if sel != AIR && self.save.player.inv[sel as usize] > 0 {
            self.save.player.inv_take(sel);
            self.save.player.offhand = sel;
            self.toast = format!("OFFHAND: {}", blocks::block_name(sel));
            self.toast_t = 90;
        } else if old != AIR {
            self.toast = "OFFHAND CLEARED".into();
            self.toast_t = 90;
        }
        self.save.player.hotbar_sync();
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
    for k in 0..4 {
        if p.worn[k] != AIR {
            p.armor_dur[k] = p.armor_dur[k].saturating_sub(loss);
            if p.armor_dur[k] == 0 {
                p.worn[k] = AIR;
                let _ = k;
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
            Screen::World | Screen::Inventory | Screen::Chest(_) | Screen::Furnace(_)
            | Screen::Pause | Screen::SignEdit { .. } | Screen::Jukebox | Screen::Dead => {
                self.draw_world_scene(fb, cache);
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

    fn draw_title_bg(&self, fb: &mut Fb, cache: &TileCache) {
        // A simple sky/terrain vignette behind menu panels.
        let fl = render::sky_light(DAY_LEN / 4);
        for y in 0..fb.h {
            let t = y as f32 / fb.h as f32;
            let k = (1.0 - t).powf(1.3);
            let r = (fl.sky_horizon.0 + (fl.sky_zenith.0 - fl.sky_horizon.0) * k) as u8;
            let g = (fl.sky_horizon.1 + (fl.sky_zenith.1 - fl.sky_horizon.1) * k) as u8;
            let b = (fl.sky_horizon.2 + (fl.sky_zenith.2 - fl.sky_horizon.2) * k) as u8;
            let c = render::rgb(r, g, b);
            fb.fill_rect(0, y as i32, fb.w as i32, 1, c);
        }
        // Ground strip with repeated grass tiles.
        let tile = blocks::face_tile(crate::GRASS, 0);
        for x in (0..fb.w).step_by(32) {
            fb.draw_tile(cache, tile, x as i32, 184, 2, (170, 190, 170));
        }
        fb.fill_rect(0, 216, fb.w as i32, 24, render::rgb(42, 36, 30));
    }

    fn draw_title(&mut self, fb: &mut Fb, cache: &TileCache) {
        self.draw_title_bg(fb, cache);
        fb.text_centered(26, "VoXide", (0xF4, 0xF4, 0xF4), 5);
        fb.text_centered(76, "DELUXE  -  PC PORT", (0xE8, 0xD8, 0x80), 2);
        let items = [
            "PLAY GAME",
            "LOAD WORLD",
            "SETTINGS",
            "CONTROLS",
            "CREDITS",
            "QUIT",
        ];
        for (i, s) in items.iter().enumerate() {
            let y = 108 + i as i32 * 16;
            let sel = i == self.menu_sel;
            if sel {
                fb.fill_rect(60, y - 3, 200, 14, render::rgb(0x22, 0x22, 0x22));
                fb.outline(60, y - 3, 200, 14, render::rgb(0xFF, 0xFF, 0xA0));
            }
            let c = if sel { (0xFF, 0xFF, 0xA0) } else { (0xE0, 0xE0, 0xE0) };
            fb.text_centered(y, s, c, 1);
        }
        fb.text_centered(
            218,
            &format!("CARD: {}", self.card_path.display()),
            (0xC8, 0xC8, 0xD0),
            1,
        );
        fb.text(4, 228, "W/S: SELECT   ENTER: OK   ESC: QUIT", (0xA8, 0xA8, 0xB8), 1);
        fb.text(4, 6, concat!("V", env!("CARGO_PKG_VERSION")), (0xC8, 0xC8, 0xD0), 1);
    }

    fn draw_new_world(&mut self, fb: &mut Fb, cache: &TileCache) {
        self.draw_title_bg(fb, cache);
        fb.text_centered(14, "NEW WORLD", (0xF0, 0xF0, 0xF0), 2);
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(28, 38, 264, 164, p);
        fb.outline(28, 38, 264, 164, render::rgb(20, 20, 20));
        let rows = [
            format!("GAME MODE: {}", if self.new_world.creative { "CREATIVE" } else { "SURVIVAL" }),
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
            format!(
                "SEED: {}",
                if self.new_world.seed_text.is_empty() {
                    "(0 - default)".to_string()
                } else {
                    self.new_world.seed_text.clone()
                }
            ),
        ];
        for (i, s) in rows.iter().enumerate() {
            let y = 52 + i as i32 * 22;
            let sel = i == self.new_world.sel;
            if sel {
                fb.fill_rect(36, y - 3, 248, 16, render::rgb(0x55, 0x66, 0x99));
            }
            let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x28, 0x28, 0x30) };
            fb.text_plain(48, y, s, c, 1);
        }
        fb.text_plain(40, 152, "LEFT/RIGHT: CHANGE   TYPE DIGITS FOR SEED", (0x3A, 0x3A, 0x3A), 1);
        fb.text_plain(40, 166, "ENTER: CREATE WORLD      ESC: BACK", (0x3A, 0x3A, 0x3A), 1);
        fb.text_plain(40, 182, "SEED 0 IS THE SAME WORLD AS THE PS1 DEFAULT", (0x50, 0x30, 0x30), 1);
        fb.text_centered(212, "WORLD SAVES USE PS1 MEMORY-CARD FORMAT (VOXS v21)", (0xFF, 0xFF, 0xD0), 1);
    }

    fn draw_load_list(&mut self, fb: &mut Fb, cache: &TileCache) {
        self.draw_title_bg(fb, cache);
        fb.text_centered(12, "LOAD WORLD", (0xF0, 0xF0, 0xF0), 2);
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(16, 34, 288, 172, p);
        fb.outline(16, 34, 288, 172, render::rgb(20, 20, 20));
        if self.load_entries.is_empty() {
            fb.text_centered(100, "NO SAVES ON THIS CARD", (0x50, 0x20, 0x20), 1);
        } else {
            let n = self.load_entries.len();
            let vis = 8usize;
            let start = if n <= vis {
                0
            } else {
                self.load_sel.saturating_sub(3).min(n - vis)
            };
            for row in 0..vis {
                let i = start + row;
                let Some(e) = self.load_entries.get(i) else { break };
                let y = 42 + row as i32 * 15;
                let sel = i == self.load_sel;
                if sel {
                    fb.fill_rect(22, y - 2, 276, 13, render::rgb(0x55, 0x66, 0x99));
                }
                let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x28, 0x28, 0x30) };
                let name = save::clean_name_str(&e.name);
                let mode = match e.summary {
                    Some(s) if s.flags & 1 != 0 => "CREATIVE",
                    Some(_) => "SURVIVAL",
                    None => "UNREADABLE",
                };
                let line = format!("{:02} {:10} {:3} BLKS  {}", e.slot + 1, name, e.blocks, mode);
                fb.text_plain(26, y, &line, c, 1);
            }
            if n > vis {
                fb.text_plain(250, 38, &format!("{}/{}", self.load_sel + 1, n), (0x30, 0x30, 0x40), 1);
            }
            if let Some(e) = self.load_entries.get(self.load_sel) {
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
                    fb.text_centered(178, &format!(
                        "DAY {}  EDITS {}  {}  HP {}  V{}",
                        sm.day / DAY_LEN,
                        sm.edits,
                        dim,
                        sm.health,
                        sm.version
                    ), (0x28, 0x28, 0x30), 1);
                }
            }
        }
        if let Some(err) = &self.load_error {
            fb.text_centered(194, err, (0xB0, 0x20, 0x20), 1);
        }
        fb.text(20, 214, "W/S: SELECT   ENTER: LOAD   ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_settings(&mut self, fb: &mut Fb) {
        fb.text_centered(10, "OPTIONS", (0xF0, 0xF0, 0xF0), 2);
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(22, 32, 276, 176, p);
        fb.outline(22, 32, 276, 176, render::rgb(20, 20, 20));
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
        let rows = [
            format!("BRIGHTNESS: {}", self.settings.brightness.label().as_str()),
            format!("UI SAFE AREA: {}", safe),
            format!("MUSIC VOLUME: {}%", self.settings.music_volume),
            format!("SFX VOLUME: {}%", self.settings.sfx_volume),
            format!("LOOK SPEED X: {}%", self.settings.look_speed_percent),
            format!("INVERT LOOK Y: {}", if self.settings.invert_y() { "ON" } else { "OFF" }),
            format!(
                "VIEW BOBBING: {}",
                if self.settings.game_flags() & (1 << 3) != 0 { "ON" } else { "OFF" }
            ),
            format!("LOOK SPEED Y: {}%", look_y),
            format!(
                "TOGGLE SPRINT: {}",
                if self.settings.game_flags() & (1 << 5) != 0 { "ON" } else { "OFF" }
            ),
            format!(
                "TOGGLE SNEAK: {}",
                if self.settings.game_flags() & (1 << 6) != 0 { "ON" } else { "OFF" }
            ),
            format!(
                "30 FPS CAP: {}",
                if self.fps_cap_30() { "ON" } else { "OFF" }
            ),
            "SAVE SETTINGS".to_string(),
            "BACK".to_string(),
        ];
        for (i, s) in rows.iter().enumerate() {
            let y = 40 + i as i32 * 12;
            let sel = i == self.settings_sel;
            if sel {
                fb.fill_rect(28, y - 2, 264, 11, render::rgb(0x55, 0x66, 0x99));
            }
            let c = if sel { (0xFF, 0xFF, 0xFF) } else { (0x28, 0x28, 0x30) };
            fb.text_plain(36, y, s, c, 1);
        }
        fb.text_plain(
            28,
            186,
            &format!(
                "{}  {}",
                self.settings_msg,
                if self.settings_format_ok { "(PRESS ENTER AGAIN TO FORMAT)" } else { "" }
            ),
            (0x40, 0x20, 0x20),
            1,
        );
        fb.text(24, 214, "W/S: ROW   A/D: CHANGE   ENTER: OK   ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
    }

    fn draw_controls(&mut self, fb: &mut Fb) {
        let p = render::rgb(0xC6, 0xC6, 0xC6);
        fb.fill_rect(16, 14, 288, 204, p);
        fb.outline(16, 14, 288, 204, render::rgb(20, 20, 20));
        fb.text_centered(22, "CONTROLS - PC PORT", (0x20, 0x20, 0x30), 2);
        let lines = [
            "W A S D ......... MOVE / STRAFE",
            "MOUSE ........... LOOK",
            "LEFT CLICK ...... ATTACK MOB / MINE (HOLD)",
            "RIGHT CLICK ..... USE / PLACE / FEED / BOW",
            "SPACE ........... JUMP / SWIM / FLY UP",
            "SHIFT ........... SNEAK / FLY DOWN",
            "CTRL ............ SPRINT",
            "1-9 / WHEEL ..... HOTBAR SLOT",
            "E ............... INVENTORY & CRAFTING",
            "  IN INVENTORY .. G/U ARMOR  V WEAPON  H OFFHAND",
            "Q ............... DROP ONE (SHIFT+Q: STACK)",
            "R ............... SORT HOTBAR",
            "F3 .............. TOGGLE DEBUG INFO",
            "F1 .............. HIDE HUD",
            "L ............... TOGGLE TIME-OF-DAY LOCK",
            "TAB ............. SWITCH PANE IN CONTAINERS",
            "ESC ............. PAUSE / BACK",
            "JUKEBOX: RIGHT CLICK TO OPEN, W/S TRACK,",
            "A/D MODE, ENTER PLAY, Q STOP, ESC CLOSE.",
            "PS1 SAVES: COPY A 128 KiB .mcd/.mcr IMAGE TO",
            "OR FROM A PLAYSTATION MEMORY CARD. FILES ARE",
            "BESLES-00000VOXIDE01..99, TITLE 'VOXIDE DELUXE'.",
        ];
        for (i, s) in lines.iter().enumerate() {
            fb.text_plain(26, 38 + i as i32 * 8, s, (0x28, 0x28, 0x30), 1);
        }
        fb.text_centered(224, "ENTER / ESC: BACK", (0xFF, 0xFF, 0xFF), 1);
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
        );
        render::render_entities(fb, cache, &self.world, &cam, self.save.day, &self.sim);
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

        // Hotbar layout.
        let slot_w = 18i32;
        let x0 = (fb.w as i32 - HOTBAR_VIS as i32 * slot_w) / 2;
        let y0 = fb.h as i32 - 22;
        fb.fill_rect(x0 - 2, y0 - 2, HOTBAR_VIS as i32 * slot_w + 4, slot_w + 4, render::rgb(24, 24, 30));
        for j in 0..HOTBAR_VIS {
            let sx = x0 + j as i32 * slot_w;
            fb.fill_rect(sx, y0, 17, 17, render::rgb(54, 54, 62));
            fb.outline(sx, y0, 17, 17, render::rgb(30, 30, 36));
            let item = self.save.player.hotbar[j];
            if item != AIR {
                let tile = blocks::icon_tile(item);
                let mut tint = (255u8, 255u8, 255u8);
                if let Some((t, _)) = crate::armor_piece(item) {
                    let c = blocks::armor_tint(t);
                    tint = c;
                }
                fb.draw_tile(cache, tile, sx + 1, y0 + 1, 1, (tint.0 as u8 / 2 + 64, tint.1 as u8 / 2 + 64, tint.2 as u8 / 2 + 64));
                let cnt = self.save.player.inv[item as usize];
                if cnt != 1 && !mode::creative() {
                    let s = if cnt > 99 { "99".to_string() } else { format!("{}", cnt) };
                    let tx = sx + 17 - s.len() as i32 * 8;
                    fb.text_plain(tx, y0 + 10, &s, (255, 255, 255), 1);
                }
            }
            if j == self.save.player.hotbar_sel {
                let c = render::rgb(245, 245, 245);
                fb.outline(sx - 2, y0 - 2, 21, 21, c);
                fb.outline(sx - 1, y0 - 1, 19, 19, c);
            }
        }
        // Equipped tool slot left of hotbar.
        let target_kind = if self.pick.hit {
            self.world.get(self.world.dim, self.pick.bx, self.pick.by, self.pick.bz)
        } else {
            AIR
        };
        let (tc, tt) = hud_tool(&self.save.player, target_kind);
        if tt > 0 {
            let tx = x0 - 24;
            fb.fill_rect(tx - 2, y0 - 2, 21, 21, render::rgb(24, 24, 30));
            fb.fill_rect(tx, y0, 17, 17, render::rgb(54, 54, 62));
            let tile = match tc {
                crate::TOOL_AXE => tex::T_AXE,
                crate::TOOL_SHOVEL => tex::T_SHOVEL,
                crate::TOOL_SWORD => tex::T_SWORD,
                _ => tex::T_PICK,
            };
            let tint = match tt {
                1 => (140, 100, 55),
                2 => (115, 115, 120),
                3 => (205, 205, 210),
                _ => (90, 220, 220),
            };
            fb.draw_tile(cache, tile, tx + 1, y0 + 1, 1, tint);
        }
        // Hotbar caption / toast.
        let p = &self.save.player;
        let name_line = if !self.toast.is_empty() {
            self.toast.clone()
        } else if p.selected != AIR {
            format!("{}  x{}", blocks::block_name(p.selected), if mode::creative() { 999 } else { p.inv[p.selected as usize] })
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
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.55);
        let px = 8;
        let py = 8;
        let pw = 304;
        let ph = 224;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        fb.text(px + 8, py + 5, "INVENTORY & CRAFTING", (0x20, 0x20, 0x30), 1);
        fb.text(px + pw - 104, py + 5, if self.craft.at_bench { "AT CRAFTING TABLE" } else { "POCKET RECIPES" }, (0x20, 0x20, 0x30), 1);
        let tabs = ["BLOCKS", "GEAR", "ITEMS", "FOOD"];
        let mut tx = px + 8;
        for (i, t) in tabs.iter().enumerate() {
            let sel = i == self.craft.tab;
            let w = font::text_width(t, 1) + 6;
            if sel {
                fb.fill_rect(tx - 2, py + 16, w, 12, render::rgb(0x55, 0x66, 0x99));
            }
            fb.text(tx, py + 18, t, if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) }, 1);
            tx += w + 8;
        }
        fb.text(px + pw - 94, py + 18, &format!("TAB:{}", self.craft.tab + 1), (0x40, 0x40, 0x50), 1);
        let recs = self.visible_recipes();
        let list_x = px + 8;
        let list_y = py + 32;
        let row_h = 14;
        let vis = 12usize;
        self.clamp_craft_sel();
        for row in 0..vis {
            let idx = self.craft.scroll + row;
            let y = list_y + row as i32 * row_h;
            if idx >= recs.len() {
                break;
            }
            let ri = recs[idx];
            let r = &RECIPES[ri];
            let sel = idx == self.craft.sel;
            if sel {
                fb.fill_rect(list_x - 2, y - 1, 200, row_h - 1, render::rgb(0x55, 0x66, 0x99));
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
            fb.text_plain(list_x + 122, y, &need, col, 1);
        }
        // Owned pack icons on right.
        fb.text_plain(px + 216, py + 32, "PACK", (0x20, 0x20, 0x30), 1);
        let mut shown = 0;
        for k in 0..BLOCK_KINDS {
            let cnt = self.save.player.inv[k];
            if cnt == 0 {
                continue;
            }
            let col = shown % 5;
            let row = shown / 5;
            if row >= 10 {
                break;
            }
            let x = px + 216 + col as i32 * 17;
            let y = py + 46 + row as i32 * 17;
            fb.fill_rect(x, y, 16, 16, render::rgb(54, 54, 62));
            fb.draw_tile(cache, blocks::icon_tile(k as u8), x, y, 1, (128, 128, 128));
            if cnt > 1 {
                let s = if cnt > 99 { "99".to_string() } else { format!("{}", cnt) };
                fb.text_plain(x + 16 - s.len() as i32 * 8, y + 8, &s, (255, 255, 255), 1);
            }
            shown += 1;
        }
        fb.text_plain(
            px + 8,
            py + ph - 36,
            &format!(
                "W/S: RECIPE   A/D: TAB   ENTER: CRAFT   SHIFT+ENTER: CRAFT MAX   C: FILTER {}",
                if self.craft.hide { "ON" } else { "OFF" }
            ),
            (0x28, 0x28, 0x30),
            1,
        );
        fb.text_plain(
            px + 8,
            py + ph - 22,
            &format!(
                "G: WEAR  U: REMOVE  V: WEAPON({})  H: OFFHAND  E/ESC: CLOSE",
                match self.save.player.weapon {
                    TOOL_NONE => "HAND",
                    TOOL_SWORD => "SWORD",
                    TOOL_PICK => "PICK",
                    crate::TOOL_AXE => "AXE",
                    crate::TOOL_SHOVEL => "SHOVEL",
                    _ => "?",
                }
            ),
            (0x28, 0x28, 0x30),
            1,
        );
    }

    fn draw_chest(&mut self, fb: &mut Fb, cache: &TileCache) {
        let idx = match self.screen {
            Screen::Chest(i) => i,
            _ => return,
        };
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.55);
        let px = 20;
        let py = 20;
        let pw = 280;
        let ph = 200;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        fb.text(px + 10, py + 8, "CHEST", (0x20, 0x20, 0x30), 1);
        fb.text(px + pw - 120, py + 8, if self.chest_in_chest { "[CHEST]" } else { "[HOTBAR]" }, (0x20, 0x20, 0x30), 1);
        let list = self.chest_nonzero(idx);
        fb.text_plain(px + 10, py + 26, "CHEST CONTENTS", (0x28, 0x28, 0x30), 1);
        for (i, &k) in list.iter().enumerate().take(12) {
            let y = py + 38 + i as i32 * 14;
            let sel = self.chest_in_chest && i == self.chest_sel;
            if sel {
                fb.fill_rect(px + 6, y - 1, 130, 13, render::rgb(0x55, 0x66, 0x99));
            }
            let cnt = self.save.chests[idx].inv[k as usize];
            let c = if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) };
            fb.text_plain(px + 10, y, &format!("{:10} x{}", blocks::block_name(k), cnt), c, 1);
        }
        fb.text_plain(px + 148, py + 26, "YOUR HOTBAR", (0x28, 0x28, 0x30), 1);
        for j in 0..HOTBAR_VIS {
            let y = py + 38 + j as i32 * 14;
            let sel = !self.chest_in_chest && j == self.chest_sel;
            if sel {
                fb.fill_rect(px + 144, y - 1, 126, 13, render::rgb(0x55, 0x66, 0x99));
            }
            let item = self.save.player.hotbar[j];
            if item != AIR {
                fb.draw_tile(cache, blocks::icon_tile(item), px + 148, y, 1, (128, 128, 128));
                let cnt = self.save.player.inv[item as usize];
                let c = if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) };
                fb.text_plain(px + 166, y, &format!("{} x{}", blocks::block_name(item), cnt), c, 1);
            }
        }
        fb.text_plain(
            px + 10,
            py + ph - 32,
            "TAB: PANE  W/S: SELECT  ESC: CLOSE",
            (0x28, 0x28, 0x30),
            1,
        );
        fb.text_plain(
            px + 10,
            py + ph - 20,
            "ENTER: STACK   SHIFT+ENTER: ALL",
            (0x28, 0x28, 0x30),
            1,
        );
    }

    fn draw_furnace(&mut self, fb: &mut Fb, cache: &TileCache) {
        let idx = match self.screen {
            Screen::Furnace(i) => i,
            _ => return,
        };
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.55);
        let px = 40;
        let py = 40;
        let pw = 240;
        let ph = 160;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        fb.text(px + 10, py + 8, "FURNACE", (0x20, 0x20, 0x30), 1);
        if let Some(f) = self.save.furnaces.get(idx) {
            let head = if f.input != AIR {
                format!(
                    "SMELTING {} > {}",
                    blocks::block_name(f.input),
                    blocks::block_name(furnace_smelt_result(f.input))
                )
            } else {
                "EMPTY".to_string()
            };
            fb.text_plain(px + 10, py + 20, &head, (0x28, 0x28, 0x30), 1);
            fb.text_plain(px + 14, py + 30, "INPUT", (0x28, 0x28, 0x30), 1);
            if f.input != AIR {
                fb.draw_tile(cache, blocks::icon_tile(f.input), px + 14, py + 42, 1, (128, 128, 128));
                fb.text_plain(px + 34, py + 46, &format!("{} x{}", blocks::block_name(f.input), f.input_n), (0x28, 0x28, 0x30), 1);
            }
            fb.text_plain(px + 100, py + 30, "FUEL", (0x28, 0x28, 0x30), 1);
            let fuel_txt = if f.fuel % 2 == 0 {
                format!("{} SMELTS", f.fuel / 2)
            } else {
                format!("{}.5 SMELTS", f.fuel / 2)
            };
            fb.text_plain(px + 100, py + 46, &fuel_txt, (0x28, 0x28, 0x30), 1);
            fb.text_plain(
                px + 100,
                py + 62,
                &format!("PROGRESS {}%", f.progress as u32 * 100 / 600),
                (0x28, 0x28, 0x30),
                1,
            );
            fb.text_plain(px + 14, py + 84, "OUTPUT", (0x28, 0x28, 0x30), 1);
            if f.output != AIR {
                fb.draw_tile(cache, blocks::icon_tile(f.output), px + 14, py + 96, 1, (128, 128, 128));
                fb.text_plain(px + 34, py + 100, &format!("{} x{}", blocks::block_name(f.output), f.output_n), (0x28, 0x28, 0x30), 1);
            }
            let sel = self.save.player.selected;
            fb.text_plain(
                px + 10,
                py + ph - 34,
                &format!("HELD: {}", if sel == AIR { "EMPTY" } else { blocks::block_name(sel) }),
                (0x28, 0x28, 0x30),
                1,
            );
        }
        fb.text_plain(
            px + 10,
            py + ph - 20,
            "ENTER: TAKE OUTPUT / INSERT HELD INPUT OR FUEL   ESC: CLOSE",
            (0x28, 0x28, 0x30),
            1,
        );
    }

    fn draw_pause(&mut self, fb: &mut Fb) {
        fb.blend_rect(0, 0, fb.w as i32, fb.h as i32, render::rgb(0, 0, 0), 0.45);
        let px = 24;
        let py = 10;
        let pw = 272;
        let ph = 190;
        fb.fill_rect(px, py, pw, ph, render::rgb(0xC6, 0xC6, 0xC6));
        fb.outline(px, py, pw, ph, render::rgb(20, 20, 20));
        fb.text_centered(py + 8, "GAME MENU", (0x20, 0x20, 0x30), 2);
        let items = [
            "BACK TO GAME",
            "SAVE WORLD",
            "LOAD WORLD",
            "OPTIONS...",
            "CONTROLS",
            "SAVE AND QUIT TO TITLE",
            "QUIT TO DESKTOP",
        ];
        for (i, s) in items.iter().enumerate() {
            let y = py + 34 + i as i32 * 16;
            let sel = i == self.menu_sel;
            if sel {
                fb.fill_rect(px + 12, y - 2, pw - 24, 14, render::rgb(0x55, 0x66, 0x99));
            }
            let c = if sel { (255, 255, 255) } else { (0x28, 0x28, 0x30) };
            fb.text_plain(px + 24, y, s, c, 1);
        }
        if !self.save_msg.is_empty() {
            fb.text_centered(py + 152, &self.save_msg, (0x50, 0x20, 0x20), 1);
        }
        fb.text_plain(px + 16, py + 168, &format!("CARD: {}", self.card_path.display()), (0x40, 0x40, 0x50), 1);
        fb.text_centered(208, "W/S: SELECT   ENTER: OK   ESC: RESUME", (0xFF, 0xFF, 0xFF), 1);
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

fn armor_points(p: &Player) -> (i32, i32) {
    let (mut pts, mut tough) = (0, 0);
    for k in 0..4 {
        if let Some((t, _)) = crate::armor_piece(p.worn[k]) {
            if p.armor_dur[k] > 0 {
                pts += ARMOR_POINTS[t][k];
                tough += ARMOR_TOUGH[t];
            }
        }
    }
    (pts, tough)
}

fn hud_tool(p: &Player, target: u8) -> (u8, u8) {
    let class = blocks::tool_for(target);
    if class != TOOL_NONE && blocks::tool_tier(p, class) > 0 {
        return (class, blocks::tool_tier(p, class));
    }
    let w = p.weapon;
    let wt = blocks::tool_tier(p, w);
    if w != TOOL_NONE && wt > 0 {
        return (w, wt);
    }
    for c in [TOOL_PICK, crate::TOOL_AXE, crate::TOOL_SHOVEL] {
        let t = blocks::tool_tier(p, c);
        if t > 0 {
            return (c, t);
        }
    }
    (TOOL_PICK, 0)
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
        g.save.chests.push(Chest {
            x: mx,
            y: my + 1,
            z: mz,
            dim: 0,
            inv: {
                let mut inv = [0u16; BLOCK_KINDS];
                inv[crate::DIRT as usize] = 9;
                inv
            },
        });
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
        g.save.player.inv[crate::DIRT as usize] = 42;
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
        assert_eq!(h.save.player.inv[crate::DIRT as usize], 42);
        assert_eq!(h.save.player.sharpness, 2);
        assert_eq!(h.save.player.worn[0], crate::armor_item(0, 0));
        let dim = h.world.dim;
        h.world
            .ensure_chunk(crate::floor_div(mx, 16), crate::floor_div(mz, 16), &h.save.edits);
        assert_eq!(h.world.get(dim, mx, my, mz), crate::BRICK);
        assert_eq!(h.save.chests.len(), 1);
        assert_eq!(h.save.chests[0].inv[crate::DIRT as usize], 9);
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
        p.inv[crate::WOOD as usize] = 2;
        let planks = RECIPES
            .iter()
            .position(|r| r.label == "PLANKS")
            .unwrap();
        assert!(recipes::can_craft(planks, &p));
        // craft_one needs a Game; exercise the recipe rules directly.
        let r = RECIPES[planks];
        assert_eq!(r.out, crate::PLANK);
        assert_eq!(r.out_qty, 4);
        assert_eq!(r.in_qty[0], 1);
        assert_eq!(crate::blocks::break_ticks(&p, crate::STONE, false, true) > 0, true);
        // Wood pickaxe recipe is a bench recipe.
        let pick = RECIPES
            .iter()
            .position(|r| r.label == "WOOD PICKAXE")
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
}

impl Player {
    #[cfg(test)]
    fn wearing_test_marker(&mut self) {
        self.worn[0] = crate::armor_item(0, 0);
        self.armor_dur[0] = crate::ARMOR_DUR[0][0];
    }
}
