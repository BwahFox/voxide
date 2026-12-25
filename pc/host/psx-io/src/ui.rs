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
