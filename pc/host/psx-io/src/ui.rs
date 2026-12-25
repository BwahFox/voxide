//! Host mouse UI bridge for the game's PC-only menu cursor support.

pub fn poll_mouse(active: bool) -> (Option<(i16, i16)>, bool, bool, bool, i32) {
    voxide_host::ui_poll(active)
}

/// Enter/leave PC keyboard text capture for the sign editor.
pub fn set_text_mode(on: bool) {
    voxide_host::set_text_mode(on);
}

/// Pop one captured text byte (ASCII, or 8 backspace / 10 enter / 27 escape).
pub fn take_text() -> u32 {
    voxide_host::poll_text()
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

/// Publish a software-projected world vertex (camera-space x/y/z and its
/// integer screen key) to the PGXP cache. The enhanced rasterizer uses the
/// float screen position computed here instead of the PS1's integer
/// projection, plus the depth for perspective-correct texture mapping.
#[allow(clippy::too_many_arguments)]
pub fn pgxp_record_world(
    ix: i16,
    iy: i16,
    cam_x: i32,
    cam_y: i32,
    cam_z: i32,
    cx: i16,
    cy: i16,
    proj_h: i32,
) {
    if cam_z <= 0 {
        return;
    }
    let z = f64::from(cam_z);
    let x = f64::from(cx) + f64::from(proj_h) * f64::from(cam_x) / z;
    let y = f64::from(cy) - f64::from(proj_h) * f64::from(cam_y) / z;
    voxide_pgxp::record(ix, iy, x, y, z);
}

/// PC-only memory-card acceleration hook: lets the shared save job drain its
/// frame transactions immediately instead of one card frame per vblank.
pub fn fast_card() -> bool {
    voxide_host::fast_card()
}

/// Record one software-projected near-cell triangle group: post-seal integer
/// screen keys for matching, and the true unsealed camera projection for the
/// floating-point vertex position + depth. The PC renderer therefore uses
/// smooth subpixel geometry instead of snapping by the PS1 seal.
#[allow(clippy::too_many_arguments)]
pub fn pgxp_record_tri(
    keys: [(i16, i16); 3],
    cam: [(i32, i32, i32); 3],
    cx: i16,
    cy: i16,
    proj_h: i32,
) {
    let mut out = [voxide_pgxp::Projected {
        ix: 0,
        iy: 0,
        x: 0.0,
        y: 0.0,
        depth: 0.0,
    }; 3];
    for i in 0..3 {
        let (kx, ky) = keys[i];
        let (x, y, z) = cam[i];
        if z <= 0 {
            return;
        }
        let zf = f64::from(z);
        let fx = f64::from(cx) + f64::from(proj_h) * f64::from(x) / zf;
        let fy = f64::from(cy) + f64::from(proj_h) * f64::from(y) / zf;
        out[i] = voxide_pgxp::Projected {
            ix: kx,
            iy: ky,
            x: fx,
            y: fy,
            depth: zf,
        };
    }
    voxide_pgxp::record_tri(out);
}
