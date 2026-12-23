//! The shape of the options tree (menus.rs draws and steers it): which pages
//! exist, which rows each holds, where O goes. Plain data and no game state,
//! so the host tests (tools/host-tests) walk it with rustc.
//!
//!   GAME MENU (pause only)   BACK TO GAME, OPTIONS..., CONTROLS, SAVE WORLD,
//!                            LOAD WORLD, SAVE AND QUIT TO TITLE
//!   OPTIONS                  VIDEO SETTINGS..., MUSIC & SOUNDS...,
//!                            STICK SETTINGS..., GAMEPLAY..., SAVE SETTINGS,
//!                            DONE
//!
//! The title screen's SETTINGS card opens the same OPTIONS page and the same
//! four sub-pages; only the rows that need a world (CHEATS) are left off.

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Page {
    Pause,
    Options,
    Video,
    Sound,
    Sticks,
    Gameplay,
}
pub const PAGES: usize = 6;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    /// X opens a sub-page.
    Go(Page),
    /// A live setting (main.rs `setting_adjust` row): LEFT and RIGHT step it.
    Set(usize),
    Tutorial,
    SaveSettings,
    /// Up one level; from the first page, out of the tree.
    Done,
    Resume,
    Controls,
    SaveWorld,
    /// Start recording a demo (or open the stop-recording screen while one is
    /// active; menus.rs swaps the label).
    RecordDemo,
    LoadWorld,
    /// Save the world, then back to the title screen.
    SaveQuit,
    Cheats,
    /// Erase the edits of a loaded chunk (after choosing and confirmation).
    ResetChunk,
    /// Normal or peaceful difficulty for this world (saved with it).
    Difficulty,
}

pub struct Row {
    pub label: &'static str,
    pub kind: Kind,
    /// Eight pixels of air above it: Java sets DONE apart from the list.
    pub gap: bool,
}

const fn row(label: &'static str, kind: Kind) -> Row {
    Row {
        label,
        kind,
        gap: false,
    }
}
const fn apart(label: &'static str, kind: Kind) -> Row {
    Row {
        label,
        kind,
        gap: true,
    }
}

// The live settings, in the order main.rs' `setting_adjust` and
// `setting_value` number them.
pub const S_MOVE_DEADZONE: usize = 0;
pub const S_LOOK_DEADZONE: usize = 1;
pub const S_LOOK_SPEED: usize = 2;
pub const S_INVERT_Y: usize = 3;
pub const S_SFX: usize = 4;
pub const S_MUSIC: usize = 5;
pub const S_BRIGHTNESS: usize = 6;
pub const S_SCREEN_X: usize = 7;
pub const S_SCREEN_Y: usize = 8;
/// The SAVE SETTINGS row of `setting_value`: the save status.
pub const S_SAVE: usize = 9;
/// VIEW BOBBING: walk sway/roll of the camera (off by default).
pub const S_BOBBING: usize = 10;
/// UI SAFE AREA: shrink the HUD and menus toward the centre for TV overscan.
pub const S_UI_SAFE: usize = 11;
/// Always show the XYZ + FPS readout (a normal option, not a cheat).
pub const S_COORDS: usize = 12;
/// Separate vertical look speed, percent.
pub const S_LOOK_SPEED_Y: usize = 13;
/// Toggle sprint: L3 flips sprint on/off instead of ending when forward stops.
pub const S_SPRINT_TOGGLE: usize = 14;
/// Toggle sneak: Circle flips sneak on/off instead of holding it.
pub const S_SNEAK_TOGGLE: usize = 15;

const PAUSE: [Row; 8] = [
    row("BACK TO GAME", Kind::Resume),
    row("OPTIONS...", Kind::Go(Page::Options)),
    row("DIFFICULTY", Kind::Difficulty),
    row("CONTROLS", Kind::Controls),
    row("SAVE WORLD", Kind::SaveWorld),
    row("RECORD DEMO", Kind::RecordDemo),
    row("LOAD WORLD", Kind::LoadWorld),
    apart("SAVE AND QUIT TO TITLE", Kind::SaveQuit),
];
const OPTIONS: [Row; 6] = [
    row("VIDEO SETTINGS...", Kind::Go(Page::Video)),
    row("MUSIC & SOUNDS...", Kind::Go(Page::Sound)),
    row("STICK SETTINGS...", Kind::Go(Page::Sticks)),
    row("GAMEPLAY...", Kind::Go(Page::Gameplay)),
    row("SAVE SETTINGS", Kind::SaveSettings),
    apart("DONE", Kind::Done),
];
const VIDEO: [Row; 7] = [
    row("BRIGHTNESS", Kind::Set(S_BRIGHTNESS)),
    row("SCREEN X", Kind::Set(S_SCREEN_X)),
    row("SCREEN Y", Kind::Set(S_SCREEN_Y)),
    row("UI SAFE AREA", Kind::Set(S_UI_SAFE)),
    row("VIEW BOBBING", Kind::Set(S_BOBBING)),
    row("SHOW COORDINATES", Kind::Set(S_COORDS)),
    apart("DONE", Kind::Done),
];
const SOUND: [Row; 3] = [
    row("MUSIC VOLUME", Kind::Set(S_MUSIC)),
    row("SFX VOLUME", Kind::Set(S_SFX)),
    apart("DONE", Kind::Done),
];
const STICKS: [Row; 6] = [
    row("LOOK SPEED X", Kind::Set(S_LOOK_SPEED)),
    row("INVERT LOOK Y", Kind::Set(S_INVERT_Y)),
    row("LOOK DEADZONE", Kind::Set(S_LOOK_DEADZONE)),
    row("MOVE DEADZONE", Kind::Set(S_MOVE_DEADZONE)),
    row("LOOK SPEED Y", Kind::Set(S_LOOK_SPEED_Y)),
    apart("DONE", Kind::Done),
];
const GAMEPLAY: [Row; 6] = [
    row("TUTORIAL", Kind::Tutorial),
    row("CHEATS...", Kind::Cheats),
    row("RESET CHUNK...", Kind::ResetChunk),
    row("TOGGLE SPRINT", Kind::Set(S_SPRINT_TOGGLE)),
    row("TOGGLE SNEAK", Kind::Set(S_SNEAK_TOGGLE)),
    apart("DONE", Kind::Done),
];
/// The same page from the title screen: cheats act on a world that is not
/// there yet.
const GAMEPLAY_TITLE: [Row; 4] = [
    row("TUTORIAL", Kind::Tutorial),
    row("TOGGLE SPRINT", Kind::Set(S_SPRINT_TOGGLE)),
    row("TOGGLE SNEAK", Kind::Set(S_SNEAK_TOGGLE)),
    apart("DONE", Kind::Done),
];

pub fn rows(page: Page, at_title: bool) -> &'static [Row] {
    match page {
        Page::Pause => &PAUSE,
        Page::Options => &OPTIONS,
        Page::Video => &VIDEO,
        Page::Sound => &SOUND,
        Page::Sticks => &STICKS,
        Page::Gameplay if at_title => &GAMEPLAY_TITLE,
        Page::Gameplay => &GAMEPLAY,
    }
}

pub fn title_of(page: Page, at_title: bool) -> &'static str {
    match page {
        Page::Pause => "GAME MENU",
        // The title screen's button says SETTINGS; the page keeps its name.
        Page::Options if at_title => "SETTINGS",
        Page::Options => "OPTIONS",
        Page::Video => "VIDEO SETTINGS",
        Page::Sound => "MUSIC & SOUNDS",
        Page::Sticks => "STICK SETTINGS",
        Page::Gameplay => "GAMEPLAY",
    }
}

/// Where O goes from `page`; None leaves the tree (closes the pause menu, or
/// returns to the title screen).
pub fn parent(page: Page, at_title: bool) -> Option<Page> {
    match page {
        Page::Pause => None,
        Page::Options if at_title => None,
        Page::Options => Some(Page::Pause),
        _ => Some(Page::Options),
    }
}

/// The page that opens when the tree does.
pub fn first(at_title: bool) -> Page {
    if at_title {
        Page::Options
    } else {
        Page::Pause
    }
}

/// True when LEFT and RIGHT do something on the page (its hint says so).
pub fn adjusts(page: Page, at_title: bool) -> bool {
    rows(page, at_title)
        .iter()
        .any(|r| matches!(r.kind, Kind::Set(_) | Kind::Tutorial | Kind::Difficulty))
}

/// True when the page's values are kept only by SAVE SETTINGS, which it says.
pub fn holds_settings(page: Page) -> bool {
    matches!(
        page,
        Page::Options | Page::Video | Page::Sound | Page::Sticks
    )
}

/// Keep confirmed buttons latched throughout a world save, including its
/// final poll. Up and Down use held-state repeat, so replaying them could
/// move off the save row and dismiss a format prompt before it is drawn.
#[inline(always)]
pub fn during_save(previous: psx_pad::ButtonState) -> psx_pad::ButtonState {
    use psx_pad::button;
    psx_pad::ButtonState::from_bits(previous.bits() & !(button::UP | button::DOWN))
}

/// Action buttons a menu owns through release: the button that confirms or
/// closes a menu must not also jump (Cross), sneak/close (Circle), toggle
/// pause (Start) or toggle crafting (Square) on the world immediately after.
const MENU_OWNED: u16 = {
    use psx_pad::button;
    button::CROSS | button::CIRCLE | button::START | button::SQUARE
};

/// Seed the menu-owned button latch from a pad poll that was part of a menu
/// (a title press, a modal return).
#[inline(always)]
pub fn latch_buttons(pad: psx_pad::ButtonState) -> psx_pad::ButtonState {
    use psx_pad::ButtonState;
    ButtonState::from_bits(pad.bits() & MENU_OWNED)
}

/// A menu owns its action buttons through release. Suppressing only the edge
/// would still trigger held jump, sneak, pause or craft on the next world tick.
#[inline(always)]
pub fn world_pad(
    pad: psx_pad::ButtonState,
    menu_poll: bool,
    menu_held: &mut psx_pad::ButtonState,
) -> psx_pad::ButtonState {
    use psx_pad::ButtonState;
    let mut held = menu_held.bits();
    if menu_poll {
        held |= pad.bits() & MENU_OWNED;
    }
    held &= pad.bits(); // release lets the next real press through
    *menu_held = ButtonState::from_bits(held);
    ButtonState::from_bits(pad.bits() & !held)
}
