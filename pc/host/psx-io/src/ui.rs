//! Host mouse UI bridge for the game's PC-only menu cursor support.

pub fn poll_mouse(active: bool) -> (Option<(i16, i16)>, bool, bool, bool, i32) {
    voxide_host::ui_poll(active)
}

pub fn set_mouse_look_direct(on: bool) {
    voxide_host::set_mouse_look_direct(on);
}

pub fn take_mouse_look() -> (i32, i32) {
    voxide_host::take_mouse_look()
}

pub fn set_render_pacing(on: bool) {
    voxide_host::set_render_pacing(on);
}

pub fn frame_rate_unlocked() -> bool {
    voxide_host::frame_rate_unlocked()
}

pub fn frame_alpha() -> i32 {
    voxide_host::frame_alpha()
}

pub fn screen_width() -> i16 {
    voxide_host::game_width() as i16
}
