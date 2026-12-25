//! Minimal hand-written SDL2 bindings (video + events + audio via SDL2_mixer).
//! No Rust crates beyond std: the system SDL2 library is linked directly so
//! the port builds in this repo's offline toolchain.

use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_void};

pub type SdlWindow = c_void;
pub type SdlRenderer = c_void;
pub type SdlTexture = c_void;
pub type MixChunk = c_void;
pub type MixMusic = c_void;
pub type SdlGameController = c_void;

#[repr(C)]
pub struct Rect {
    pub x: c_int,
    pub y: c_int,
    pub w: c_int,
    pub h: c_int,
}

#[repr(C)]
struct SdlDisplayMode {
    format: u32,
    w: c_int,
    h: c_int,
    refresh_rate: c_int,
}

const SDL_INIT_VIDEO: u32 = 0x0000_0020;
const SDL_INIT_AUDIO: u32 = 0x0000_0010;
const SDL_INIT_GAMECONTROLLER: u32 = 0x0000_2000;
const SDL_WINDOW_SHOWN: u32 = 0x0000_0004;
const SDL_WINDOW_RESIZABLE: u32 = 0x0000_0020;
const SDL_WINDOW_ALLOW_HIGHDPI: u32 = 0x0000_2000;
const SDL_WINDOW_OPENGL: u32 = 0x0000_0002;
const SDL_WINDOW_HIDDEN: u32 = 0x0000_0008;
const SDL_RENDERER_ACCELERATED: u32 = 0x0000_0002;
const SDL_RENDERER_PRESENTVSYNC: u32 = 0x0000_0004;
const SDL_RENDERER_SOFTWARE: u32 = 0x0000_0001;
const SDL_PIXELFORMAT_ARGB8888: u32 = 0x1636_2004;
const SDL_WINDOW_FULLSCREEN_DESKTOP: u32 = 0x0000_1001;
const SDL_WINDOWPOS_CENTERED: c_int = 0x2FFF_0000;

#[link(name = "SDL2")]
extern "C" {
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_Quit();
    fn SDL_GetError() -> *const c_char;
    fn SDL_CreateWindow(
        title: *const c_char,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        flags: u32,
    ) -> *mut SdlWindow;
    fn SDL_DestroyWindow(window: *mut SdlWindow);
    fn SDL_SetWindowTitle(window: *mut SdlWindow, title: *const c_char);
    fn SDL_CreateRenderer(window: *mut SdlWindow, index: c_int, flags: u32) -> *mut SdlRenderer;
    fn SDL_DestroyRenderer(renderer: *mut SdlRenderer);
    fn SDL_SetRenderDrawColor(
        renderer: *mut SdlRenderer,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    ) -> c_int;
    fn SDL_RenderClear(renderer: *mut SdlRenderer) -> c_int;
    fn SDL_RenderCopy(
        renderer: *mut SdlRenderer,
        texture: *mut SdlTexture,
        srcrect: *const Rect,
        dstrect: *const Rect,
    ) -> c_int;
    fn SDL_RenderPresent(renderer: *mut SdlRenderer);
    fn SDL_CreateTexture(
        renderer: *mut SdlRenderer,
        format: u32,
        access: c_int,
        w: c_int,
        h: c_int,
    ) -> *mut SdlTexture;
    fn SDL_DestroyTexture(texture: *mut SdlTexture);
    fn SDL_UpdateTexture(
        texture: *mut SdlTexture,
        rect: *const Rect,
        pixels: *const c_void,
        pitch: c_int,
    ) -> c_int;
    fn SDL_GetRendererOutputSize(renderer: *mut SdlRenderer, w: *mut c_int, h: *mut c_int) -> c_int;
    fn SDL_SetWindowSize(window: *mut SdlWindow, w: c_int, h: c_int);
    fn SDL_SetWindowPosition(window: *mut SdlWindow, x: c_int, y: c_int);
    fn SDL_SetWindowFullscreen(window: *mut SdlWindow, flags: u32) -> c_int;
    fn SDL_GetDesktopDisplayMode(display_index: c_int, mode: *mut SdlDisplayMode) -> c_int;
    fn SDL_PollEvent(event: *mut c_void) -> c_int;
    fn SDL_StartTextInput();
    fn SDL_StopTextInput();
    fn SDL_Delay(ms: u32);
    fn SDL_GetTicks() -> u32;
    fn SDL_SetRelativeMouseMode(enabled: i32) -> c_int;
    fn SDL_GetRelativeMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    fn SDL_NumJoysticks() -> c_int;
    fn SDL_IsGameController(joystick_index: c_int) -> c_int;
    fn SDL_GameControllerOpen(joystick_index: c_int) -> *mut SdlGameController;
    fn SDL_GameControllerClose(controller: *mut SdlGameController);
    fn SDL_GameControllerGetAttached(controller: *mut SdlGameController) -> c_int;
    fn SDL_GameControllerGetAxis(controller: *mut SdlGameController, axis: c_int) -> i16;
    fn SDL_GameControllerGetButton(controller: *mut SdlGameController, button: c_int) -> u8;
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> c_int;
    fn SDL_GetWindowSize(window: *mut SdlWindow, w: *mut c_int, h: *mut c_int);
    fn SDL_GetMouseState(x: *mut c_int, y: *mut c_int) -> u32;
    fn SDL_ShowCursor(toggle: c_int) -> c_int;
    fn SDL_GetScancodeName(scancode: c_int) -> *const c_char;
    fn SDL_GL_SetAttribute(attr: c_int, value: c_int) -> c_int;
    fn SDL_GL_CreateContext(window: *mut SdlWindow) -> *mut c_void;
    fn SDL_GL_DeleteContext(context: *mut c_void);
    fn SDL_GL_MakeCurrent(window: *mut SdlWindow, context: *mut c_void) -> c_int;
    fn SDL_GL_GetProcAddress(name: *const c_char) -> *mut c_void;
    fn SDL_GL_SetSwapInterval(interval: c_int) -> c_int;
    fn SDL_GL_GetDrawableSize(window: *mut SdlWindow, w: *mut c_int, h: *mut c_int);
    fn SDL_GL_SwapWindow(window: *mut SdlWindow);
}

// SDL_GameController axes/buttons (SDL2 values).
pub const PAD_AXIS_LEFTX: usize = 0;
pub const PAD_AXIS_LEFTY: usize = 1;
pub const PAD_AXIS_RIGHTX: usize = 2;
pub const PAD_AXIS_RIGHTY: usize = 3;
pub const PAD_AXIS_TRIGGERLEFT: usize = 4;
pub const PAD_AXIS_TRIGGERRIGHT: usize = 5;
pub const PAD_BUTTON_A: usize = 0;
pub const PAD_BUTTON_B: usize = 1;
pub const PAD_BUTTON_X: usize = 2;
pub const PAD_BUTTON_Y: usize = 3;
pub const PAD_BUTTON_BACK: usize = 4;
pub const PAD_BUTTON_START: usize = 6;
pub const PAD_BUTTON_LEFTSTICK: usize = 7;
pub const PAD_BUTTON_RIGHTSTICK: usize = 8;
pub const PAD_BUTTON_LEFTSHOULDER: usize = 9;
pub const PAD_BUTTON_RIGHTSHOULDER: usize = 10;
pub const PAD_BUTTON_DPAD_UP: usize = 11;
pub const PAD_BUTTON_DPAD_DOWN: usize = 12;
pub const PAD_BUTTON_DPAD_LEFT: usize = 13;
pub const PAD_BUTTON_DPAD_RIGHT: usize = 14;

/// Raw gamepad snapshot polled once per frame.
#[derive(Copy, Clone, Default)]
pub struct PadRaw {
    pub connected: bool,
    pub axes: [i16; 6],
    pub buttons: u32,
}

impl PadRaw {
    #[inline]
    pub fn button(&self, b: usize) -> bool {
        b < 32 && (self.buttons & (1 << b)) != 0
    }
    pub fn any_pressed(&self) -> bool {
        self.buttons != 0
            || self.axes[PAD_AXIS_TRIGGERLEFT] > 8000
            || self.axes[PAD_AXIS_TRIGGERRIGHT] > 8000
    }
}

#[link(name = "SDL2_mixer")]
extern "C" {
    fn Mix_OpenAudio(freq: c_int, format: u16, channels: c_int, chunksize: c_int) -> c_int;
    fn Mix_CloseAudio();
    fn Mix_LoadWAV(file: *const c_char) -> *mut MixChunk;
    fn Mix_FreeChunk(chunk: *mut MixChunk);
    fn Mix_PlayChannelTimed(channel: c_int, chunk: *mut MixChunk, loops: c_int, ticks: c_int) -> c_int;
    fn Mix_AllocateChannels(numchans: c_int) -> c_int;
    fn Mix_Volume(channel: c_int, volume: c_int) -> c_int;
    fn Mix_VolumeChunk(chunk: *mut MixChunk, volume: c_int) -> c_int;
    fn Mix_HaltChannel(channel: c_int) -> c_int;
    fn Mix_LoadMUS(file: *const c_char) -> *mut MixMusic;
    fn Mix_FreeMusic(music: *mut MixMusic);
    fn Mix_PlayMusic(music: *mut MixMusic, loops: c_int) -> c_int;
    fn Mix_HaltMusic() -> c_int;
    fn Mix_VolumeMusic(volume: c_int) -> c_int;
    fn Mix_PlayingMusic() -> c_int;
}

// SDL scancodes
pub const SC_A: i32 = 4;
pub const SC_B: i32 = 5;
pub const SC_C: i32 = 6;
pub const SC_D: i32 = 7;
pub const SC_E: i32 = 8;
pub const SC_F: i32 = 9;
pub const SC_G: i32 = 10;
pub const SC_H: i32 = 11;
pub const SC_I: i32 = 12;
pub const SC_J: i32 = 13;
pub const SC_K: i32 = 14;
pub const SC_L: i32 = 15;
pub const SC_M: i32 = 16;
pub const SC_N: i32 = 17;
pub const SC_O: i32 = 18;
pub const SC_P: i32 = 19;
pub const SC_Q: i32 = 20;

pub const SC_R: i32 = 21;
pub const SC_S: i32 = 22;
pub const SC_T: i32 = 23;
pub const SC_U: i32 = 24;
pub const SC_V: i32 = 25;
pub const SC_W: i32 = 26;
pub const SC_X: i32 = 27;
pub const SC_Y: i32 = 28;
pub const SC_Z: i32 = 29;
pub const SC_1: i32 = 30;
pub const SC_2: i32 = 31;
pub const SC_3: i32 = 32;
pub const SC_4: i32 = 33;
pub const SC_5: i32 = 34;
pub const SC_6: i32 = 35;
pub const SC_7: i32 = 36;
pub const SC_8: i32 = 37;
pub const SC_9: i32 = 38;
pub const SC_0: i32 = 39;
pub const SC_RETURN: i32 = 40;
pub const SC_ESCAPE: i32 = 41;
pub const SC_BACKSPACE: i32 = 42;
pub const SC_LEFTBRACKET: i32 = 47;
pub const SC_RIGHTBRACKET: i32 = 48;
pub const SC_TAB: i32 = 43;
pub const SC_SPACE: i32 = 44;
pub const SC_F1: i32 = 58;
pub const SC_F2: i32 = 59;
pub const SC_F3: i32 = 60;
pub const SC_F11: i32 = 68;
pub const SC_F4: i32 = 61;
pub const SC_F5: i32 = 62;
pub const SC_DELETE: i32 = 76;
pub const SC_RIGHT: i32 = 79;
pub const SC_LEFT: i32 = 80;
pub const SC_DOWN: i32 = 81;
pub const SC_UP: i32 = 82;
pub const SC_LCTRL: i32 = 224;
pub const SC_LSHIFT: i32 = 225;
pub const SC_LALT: i32 = 226;
pub const SC_RCTRL: i32 = 228;
pub const SC_RSHIFT: i32 = 229;
pub const SC_RALT: i32 = 230;

const SDL_QUIT_EVENT: u32 = 0x100;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_KEYUP: u32 = 0x301;
const SDL_TEXTINPUT: u32 = 0x303;
const SDL_MOUSEMOTION: u32 = 0x400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
const SDL_MOUSEBUTTONUP: u32 = 0x402;
const SDL_MOUSEWHEEL: u32 = 0x403;

#[derive(Clone, Debug)]
pub enum Event {
    Quit,
    Key { sc: i32, down: bool, shift: bool, ctrl: bool },
    Text(char),
    MouseMove { dx: i32, dy: i32, x: i32, y: i32 },
    MouseButton { button: u8, down: bool },
    Wheel { y: i32 },
}

/// Aspect-preserving destination rectangle centred inside `out_w x out_h`.
pub fn fit_aspect_rect(out_w: i32, out_h: i32, src_w: usize, src_h: usize) -> (i32, i32, i32, i32) {
    if out_w <= 0 || out_h <= 0 || src_w == 0 || src_h == 0 {
        return (0, 0, out_w.max(1), out_h.max(1));
    }
    let src_aspect = src_w as f32 / src_h as f32;
    let out_aspect = out_w as f32 / out_h as f32;
    let (dw, dh) = if out_aspect > src_aspect {
        let dw = ((out_h as f32) * src_aspect).round().max(1.0) as i32;
        (dw.min(out_w), out_h)
    } else {
        let dh = ((out_w as f32) / src_aspect).round().max(1.0) as i32;
        (out_w, dh.min(out_h))
    };
    ((out_w - dw) / 2, (out_h - dh) / 2, dw, dh)
}

pub struct Sdl {
    pub window: *mut SdlWindow,
    pub renderer: *mut SdlRenderer,
    pub texture: *mut SdlTexture,
    pub gl_context: *mut c_void,
    pub w: usize,
    pub h: usize,
    tex_w: usize,
    tex_h: usize,
    /// Display aspect ratio used to fit the framebuffer (e.g. 4:3 or 16:9).
    aspect_w: usize,
    aspect_h: usize,
    window_scale: usize,
    pub headless: bool,
    ctrl: *mut SdlGameController,
}

unsafe impl Send for Sdl {}

impl Sdl {
    pub fn new(title: &str, w: usize, h: usize, headless: bool) -> Result<Self, String> {
        Self::new_scaled(title, w, h, headless, 3)
    }

    /// Create a window showing the `w x h` framebuffer at `scale` times its
    /// size (the game uses 3x, larger tools can use 2x).
    pub fn new_scaled(
        title: &str,
        w: usize,
        h: usize,
        headless: bool,
        scale: usize,
    ) -> Result<Self, String> {
        unsafe {
            if SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO | SDL_INIT_GAMECONTROLLER) != 0 {
                let err = std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned();
                // Audio/gamepad may be absent on a headless box; retry video only.
                if SDL_Init(SDL_INIT_VIDEO) != 0 {
                    return Err(format!("SDL_Init failed: {err}"));
                }
            }
            let title_c = CString::new(title).unwrap();
            let (ww, hh) = (w as c_int * scale as c_int, h as c_int * scale as c_int);
            let window = SDL_CreateWindow(
                title_c.as_ptr(),
                -1,
                -1,
                ww,
                hh,
                SDL_WINDOW_SHOWN | SDL_WINDOW_RESIZABLE | SDL_WINDOW_ALLOW_HIGHDPI,
            );
            if window.is_null() {
                if !headless {
                    let err =
                        std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned();
                    return Err(format!("SDL_CreateWindow failed: {err}"));
                }
            }
            let mut renderer = std::ptr::null_mut();
            if !window.is_null() {
                renderer = SDL_CreateRenderer(
                    window,
                    -1,
                    SDL_RENDERER_ACCELERATED | SDL_RENDERER_PRESENTVSYNC,
                );
                if renderer.is_null() {
                    renderer = SDL_CreateRenderer(window, -1, SDL_RENDERER_SOFTWARE);
                }
            }
            let texture = if !renderer.is_null() {
                SDL_CreateTexture(
                    renderer,
                    SDL_PIXELFORMAT_ARGB8888,
                    1, // SDL_TEXTUREACCESS_STREAMING
                    w as c_int,
                    h as c_int,
                )
            } else {
                std::ptr::null_mut()
            };
            let mut ctrl: *mut SdlGameController = std::ptr::null_mut();
            let n = SDL_NumJoysticks();
            for i in 0..n {
                if SDL_IsGameController(i) != 0 {
                    ctrl = SDL_GameControllerOpen(i);
                    if !ctrl.is_null() {
                        break;
                    }
                }
            }
            Ok(Self {
                window,
                renderer,
                texture,
                gl_context: std::ptr::null_mut(),
                w,
                h,
                tex_w: w,
                tex_h: h,
                aspect_w: w.max(1),
                aspect_h: h.max(1),
                window_scale: scale.max(1),
                headless: headless || window.is_null() || renderer.is_null(),
                ctrl,
            })
        }
    }

    /// Create a window with an OpenGL 3.3 core context instead of an
    /// SDL_Renderer. `hidden` creates an off-screen window (headless capture).
    pub fn new_gl(
        title: &str,
        w: usize,
        h: usize,
        scale: usize,
        hidden: bool,
    ) -> Result<Self, String> {
        unsafe {
            if SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO | SDL_INIT_GAMECONTROLLER) != 0 {
                let _ = SDL_Init(SDL_INIT_VIDEO);
            }
            // OpenGL 3.3 core context.
            SDL_GL_SetAttribute(17, 3); // SDL_GL_CONTEXT_MAJOR_VERSION
            SDL_GL_SetAttribute(18, 3); // SDL_GL_CONTEXT_MINOR_VERSION
            SDL_GL_SetAttribute(21, 1); // SDL_GL_CONTEXT_PROFILE_MASK = CORE
            SDL_GL_SetAttribute(5, 1); // SDL_GL_DOUBLEBUFFER
            let title_c = CString::new(title).unwrap();
            let ww = (w.max(1) * scale.max(1)) as c_int;
            let hh = (h.max(1) * scale.max(1)) as c_int;
            let mut flags = SDL_WINDOW_OPENGL | SDL_WINDOW_ALLOW_HIGHDPI;
            if hidden {
                flags |= SDL_WINDOW_HIDDEN;
            } else {
                flags |= SDL_WINDOW_SHOWN | SDL_WINDOW_RESIZABLE;
            }
            let window = SDL_CreateWindow(title_c.as_ptr(), -1, -1, ww, hh, flags);
            if window.is_null() {
                let err = std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned();
                return Err(format!("SDL_CreateWindow(GL) failed: {err}"));
            }
            let gl_context = SDL_GL_CreateContext(window);
            if gl_context.is_null() {
                let err = std::ffi::CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned();
                SDL_DestroyWindow(window);
                return Err(format!("SDL_GL_CreateContext failed: {err}"));
            }
            SDL_GL_MakeCurrent(window, gl_context);
            // The host paces frames itself (fixed 60 Hz sim / render fps cap).
            SDL_GL_SetSwapInterval(0);
            let mut ctrl: *mut SdlGameController = std::ptr::null_mut();
            let n = SDL_NumJoysticks();
            for i in 0..n {
                if SDL_IsGameController(i) != 0 {
                    ctrl = SDL_GameControllerOpen(i);
                    if !ctrl.is_null() {
                        break;
                    }
                }
            }
            Ok(Self {
                window,
                renderer: std::ptr::null_mut(),
                texture: std::ptr::null_mut(),
                gl_context,
                w,
                h,
                tex_w: 0,
                tex_h: 0,
                aspect_w: w.max(1),
                aspect_h: h.max(1),
                window_scale: scale.max(1),
                headless: hidden,
                ctrl,
            })
        }
    }

    pub fn has_gl(&self) -> bool {
        !self.gl_context.is_null() && !self.window.is_null()
    }

    /// Resolve a GL function pointer through SDL (the GL context must be current).
    pub fn gl_proc_address(name: &str) -> *const c_void {
        let Ok(c) = CString::new(name) else {
            return std::ptr::null();
        };
        unsafe { SDL_GL_GetProcAddress(c.as_ptr()) as *const c_void }
    }

    pub fn drawable_size(&self) -> (i32, i32) {
        if self.window.is_null() {
            return (0, 0);
        }
        let (mut w, mut h) = (0, 0);
        unsafe {
            if !self.gl_context.is_null() {
                SDL_GL_GetDrawableSize(self.window, &mut w, &mut h);
            }
            if w <= 0 || h <= 0 {
                SDL_GetWindowSize(self.window, &mut w, &mut h);
            }
        }
        (w, h)
    }

    pub fn gl_swap_window(&self) {
        if !self.window.is_null() && !self.gl_context.is_null() {
            unsafe { SDL_GL_SwapWindow(self.window) };
        }
    }

    pub fn gl_make_current(&self) {
        if !self.window.is_null() && !self.gl_context.is_null() {
            unsafe { SDL_GL_MakeCurrent(self.window, self.gl_context) };
        }
    }

    /// Largest integer window scale that fits comfortably on the primary
    /// display (falling back to 3x when the display mode is unavailable).
    pub fn auto_scale(w: usize, h: usize) -> usize {
        unsafe {
            let mut mode = SdlDisplayMode {
                format: 0,
                w: 0,
                h: 0,
                refresh_rate: 0,
            };
            if SDL_GetDesktopDisplayMode(0, &mut mode) == 0 && mode.w > 0 && mode.h > 0 && w > 0 && h > 0 {
                let sx = (mode.w as f32 * 0.90) / w as f32;
                let sy = (mode.h as f32 * 0.90) / h as f32;
                let s = sx.min(sy).floor() as i32;
                return s.clamp(1, 16) as usize;
            }
        }
        3
    }

    pub fn scale_value(pref: u8, w: usize, h: usize) -> usize {
        if pref == 0 {
            Self::auto_scale(w, h)
        } else {
            pref.clamp(1, 16) as usize
        }
    }

    pub fn set_display_aspect(&mut self, aw: usize, ah: usize) {
        self.aspect_w = aw.max(1);
        self.aspect_h = ah.max(1);
        if !self.headless && !self.window.is_null() {
            // Keep the window shaped like the selected display aspect so the
            // stretched/scaled image fills it without pillarboxing.
            let s = self.window_scale.max(1);
            self.set_window_scale(s);
        }
    }

    pub fn window_scale(&self) -> usize {
        if self.window.is_null() {
            return 1;
        }
        let (mut ww, mut wh) = (0, 0);
        unsafe { SDL_GetWindowSize(self.window, &mut ww, &mut wh) };
        if ww <= 0 || self.w == 0 {
            return 1;
        }
        ((ww as usize + self.w - 1) / self.w).max(1)
    }

    pub fn set_window_scale(&mut self, scale: usize) {
        if self.headless || self.window.is_null() {
            return;
        }
        let s = scale.clamp(1, 16) as c_int;
        self.window_scale = scale.clamp(1, 16);
        let ww = self.w as c_int * s;
        let wh = (self.w as c_int * self.aspect_h as c_int / self.aspect_w as c_int) * s;
        unsafe {
            SDL_SetWindowSize(self.window, ww, wh.max(1));
            SDL_SetWindowPosition(self.window, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED);
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        if self.headless || self.window.is_null() {
            return;
        }
        unsafe {
            SDL_SetWindowFullscreen(
                self.window,
                if on { SDL_WINDOW_FULLSCREEN_DESKTOP } else { 0 },
            );
        }
    }

    pub fn apply_display(&mut self, scale_pref: u8, fullscreen: bool) {
        self.set_fullscreen(fullscreen);
        if !fullscreen {
            self.set_window_scale(Self::scale_value(scale_pref, self.w, self.h));
        }
    }

    pub fn set_title(&mut self, title: &str) {
        if !self.window.is_null() {
            if let Ok(c) = CString::new(title) {
                unsafe { SDL_SetWindowTitle(self.window, c.as_ptr()) };
            }
        }
    }

    pub fn set_scale_quality(quality: u8) {
        let name = CString::new("SDL_RENDER_SCALE_QUALITY").unwrap();
        let val = CString::new(if quality == 0 { "0" } else if quality == 1 { "1" } else { "2" }).unwrap();
        unsafe { SDL_SetHint(name.as_ptr(), val.as_ptr()) };
    }

    pub fn present(&mut self, pixels: &[u32]) {
        let (w, h) = (self.w, self.h);
        self.present_sized(pixels, w, h);
    }

    /// Present an arbitrary-sized streaming frame (the PC enhanced renderer
    /// outputs e.g. 640x480 or 1280x960), recreating the texture when the
    /// frame size changes.
    pub fn present_sized(&mut self, pixels: &[u32], w: usize, h: usize) {
        if self.headless || self.renderer.is_null() {
            return;
        }
        if w == 0 || h == 0 {
            return;
        }
        unsafe {
            if self.texture.is_null() || self.tex_w != w || self.tex_h != h {
                if !self.texture.is_null() {
                    SDL_DestroyTexture(self.texture);
                }
                self.texture = SDL_CreateTexture(
                    self.renderer,
                    SDL_PIXELFORMAT_ARGB8888,
                    1, // SDL_TEXTUREACCESS_STREAMING
                    w as c_int,
                    h as c_int,
                );
                self.tex_w = w;
                self.tex_h = h;
                if self.texture.is_null() {
                    return;
                }
            }
            SDL_UpdateTexture(
                self.texture,
                std::ptr::null(),
                pixels.as_ptr() as *const c_void,
                (w * 4) as c_int,
            );
            SDL_SetRenderDrawColor(self.renderer, 0, 0, 0, 255);
            SDL_RenderClear(self.renderer);
            let (mut ow, mut oh) = (0, 0);
            if SDL_GetRendererOutputSize(self.renderer, &mut ow, &mut oh) != 0
                || ow <= 0
                || oh <= 0
            {
                ow = self.w as c_int;
                oh = self.h as c_int;
            }
            // Fit the selected display aspect (4:3 by default, 16:9 with
            // PC widescreen): pillarbox ultrawide / letterbox tall windows.
            let (dx, dy, dw, dh) = fit_aspect_rect(ow, oh, self.aspect_w, self.aspect_h);
            let dst = Rect {
                x: dx,
                y: dy,
                w: dw,
                h: dh,
            };
            SDL_RenderCopy(
                self.renderer,
                self.texture,
                std::ptr::null(),
                &dst,
            );
            SDL_RenderPresent(self.renderer);
        }
    }

    pub fn poll_events(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        let mut raw = [0u8; 64];
        unsafe {
            while SDL_PollEvent(raw.as_mut_ptr() as *mut c_void) != 0 {
                let ty = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                match ty {
                    SDL_QUIT_EVENT => out.push(Event::Quit),
                    SDL_KEYDOWN | SDL_KEYUP => {
                        let down = ty == SDL_KEYDOWN;
                        let sc = i32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]);
                        let mods = u16::from_le_bytes([raw[24], raw[25]]);
                        out.push(Event::Key {
                            sc,
                            down,
                            shift: mods & 0x0003 != 0,
                            ctrl: mods & 0x00C0 != 0,
                        });
                    }
                    SDL_TEXTINPUT => {
                        let s = &raw[12..44];
                        let end = s.iter().position(|&b| b == 0).unwrap_or(32);
                        if let Ok(text) = std::str::from_utf8(&s[..end]) {
                            for ch in text.chars() {
                                out.push(Event::Text(ch));
                            }
                        }
                    }
                    SDL_MOUSEMOTION => {
                        let x = i32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
                        let y = i32::from_le_bytes([raw[24], raw[25], raw[26], raw[27]]);
                        let dx = i32::from_le_bytes([raw[28], raw[29], raw[30], raw[31]]);
                        let dy = i32::from_le_bytes([raw[32], raw[33], raw[34], raw[35]]);
                        out.push(Event::MouseMove { dx, dy, x, y });
                    }
                    SDL_MOUSEBUTTONDOWN | SDL_MOUSEBUTTONUP => {
                        let button = raw[16];
                        out.push(Event::MouseButton {
                            button,
                            down: ty == SDL_MOUSEBUTTONDOWN,
                        });
                    }
                    SDL_MOUSEWHEEL => {
                        let y = i32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
                        out.push(Event::Wheel { y });
                    }
                    _ => {}
                }
            }
        }
        out
    }

    pub fn delay(ms: u32) {
        unsafe { SDL_Delay(ms) };
    }
    pub fn ticks() -> u32 {
        unsafe { SDL_GetTicks() }
    }
    pub fn set_relative_mouse(&self, on: bool) {
        unsafe { SDL_SetRelativeMouseMode(on as i32) };
    }
    pub fn show_cursor(&self, on: bool) {
        unsafe { SDL_ShowCursor(on as c_int) };
    }
    pub fn window_size(&self) -> (i32, i32) {
        if self.window.is_null() {
            return (0, 0);
        }
        let (mut w, mut h) = (0, 0);
        unsafe { SDL_GetWindowSize(self.window, &mut w, &mut h) };
        (w, h)
    }
    pub fn mouse_state(&self) -> (i32, i32) {
        let (mut x, mut y) = (0, 0);
        unsafe { SDL_GetMouseState(&mut x, &mut y) };
        (x, y)
    }
    pub fn key_name(scancode: i32) -> String {
        let p = unsafe { SDL_GetScancodeName(scancode as c_int) };
        if p.is_null() {
            return format!("KEY{}", scancode);
        }
        let s = unsafe { std::ffi::CStr::from_ptr(p) }
            .to_string_lossy()
            .to_ascii_uppercase();
        if s.is_empty() || s == "UNKNOWN" {
            format!("KEY{}", scancode)
        } else {
            s
        }
    }
    pub fn mouse_delta(&self) -> (i32, i32) {
        let (mut x, mut y) = (0, 0);
        unsafe { SDL_GetRelativeMouseState(&mut x, &mut y) };
        (x, y)
    }
    pub fn start_text_input(&self) {
        unsafe { SDL_StartTextInput() };
    }
    pub fn stop_text_input(&self) {
        unsafe { SDL_StopTextInput() };
    }

    /// Poll the first SDL game controller (hot-plugging one if it appears).
    pub fn poll_pad(&mut self) -> PadRaw {
        unsafe {
            if !self.ctrl.is_null() && SDL_GameControllerGetAttached(self.ctrl) == 0 {
                SDL_GameControllerClose(self.ctrl);
                self.ctrl = std::ptr::null_mut();
            }
            if self.ctrl.is_null() {
                let n = SDL_NumJoysticks();
                for i in 0..n {
                    if SDL_IsGameController(i) != 0 {
                        let c = SDL_GameControllerOpen(i);
                        if !c.is_null() {
                            self.ctrl = c;
                            break;
                        }
                    }
                }
            }
            if self.ctrl.is_null() {
                return PadRaw::default();
            }
            let mut axes = [0i16; 6];
            for (i, a) in axes.iter_mut().enumerate() {
                *a = SDL_GameControllerGetAxis(self.ctrl, i as c_int);
            }
            let mut buttons = 0u32;
            for b in 0..15usize {
                if SDL_GameControllerGetButton(self.ctrl, b as c_int) != 0 {
                    buttons |= 1 << b;
                }
            }
            PadRaw {
                connected: true,
                axes,
                buttons,
            }
        }
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        unsafe {
            if !self.ctrl.is_null() {
                SDL_GameControllerClose(self.ctrl);
                self.ctrl = std::ptr::null_mut();
            }
            if !self.texture.is_null() {
                SDL_DestroyTexture(self.texture);
            }
            if !self.renderer.is_null() {
                SDL_DestroyRenderer(self.renderer);
            }
            if !self.gl_context.is_null() {
                SDL_GL_DeleteContext(self.gl_context);
                self.gl_context = std::ptr::null_mut();
            }
            if !self.window.is_null() {
                SDL_DestroyWindow(self.window);
            }
            SDL_Quit();
        }
    }
}

/// Simple SDL2_mixer wrapper. Missing assets simply silence the port.
pub struct Mixer {
    pub ok: bool,
    pub volume: i32,
    chunks: std::collections::HashMap<String, *mut MixChunk>,
    music: *mut MixMusic,
}

impl Mixer {
    pub fn new() -> Self {
        let ok = unsafe {
            // AUDIO_S16SYS = 0x8010 on little-endian hosts.
            let ok = Mix_OpenAudio(44_100, 0x8010, 2, 1024) == 0;
            if ok {
                Mix_AllocateChannels(32);
            }
            ok
        };
        Self {
            ok,
            volume: 100,
            chunks: std::collections::HashMap::new(),
            music: std::ptr::null_mut(),
        }
    }
    pub fn set_volume(&mut self, pct: i32) {
        self.volume = pct.clamp(0, 100);
        if self.ok {
            unsafe {
                Mix_Volume(-1, (self.volume * 128 / 100).clamp(0, 128));
            }
        }
    }
    pub fn play_wav(&mut self, key: &str, path: &str) {
        if !self.ok {
            return;
        }
        let chunk = if let Some(&c) = self.chunks.get(key) {
            c
        } else {
            let Ok(c) = CString::new(path) else {
                return;
            };
            let ptr = unsafe { Mix_LoadWAV(c.as_ptr()) };
            if ptr.is_null() {
                return;
            }
            self.chunks.insert(key.to_string(), ptr);
            ptr
        };
        unsafe {
            Mix_VolumeChunk(chunk, (self.volume * 128 / 100).clamp(0, 128));
            Mix_PlayChannelTimed(-1, chunk, 0, -1);
        }
    }
    /// Play a WAV at an explicit 0..=128 level. `channel` -1 picks a free
    /// channel; a PS1 voice number reserves a fixed channel so key-off/cutoff
    /// can stop that voice and a re-key replaces its previous sound.
    pub fn play_wav_volume_on_loops(
        &mut self,
        channel: i32,
        key: &str,
        path: &str,
        volume: i32,
        loops: bool,
    ) {
        if !self.ok {
            return;
        }
        let chunk = if let Some(&c) = self.chunks.get(key) {
            c
        } else {
            let Ok(c) = CString::new(path) else {
                return;
            };
            let ptr = unsafe { Mix_LoadWAV(c.as_ptr()) };
            if ptr.is_null() {
                return;
            }
            self.chunks.insert(key.to_string(), ptr);
            ptr
        };
        unsafe {
            let ch = Mix_PlayChannelTimed(channel, chunk, if loops { -1 } else { 0 }, -1);
            if ch >= 0 {
                Mix_Volume(ch, volume.clamp(0, 128));
            }
        }
    }
    pub fn play_wav_volume_on(&mut self, channel: i32, key: &str, path: &str, volume: i32) {
        self.play_wav_volume_on_loops(channel, key, path, volume, false);
    }
    pub fn play_wav_volume(&mut self, key: &str, path: &str, volume: i32) {
        self.play_wav_volume_on(-1, key, path, volume);
    }
    pub fn halt_channel(&self, channel: i32) {
        if self.ok && channel >= 0 {
            unsafe { Mix_HaltChannel(channel) };
        }
    }
    pub fn stop_all(&self) {
        if self.ok {
            unsafe { Mix_HaltChannel(-1) };
        }
    }

    pub fn play_music_file(&mut self, path: &str, pct: i32, loops: bool) -> bool {
        if !self.ok {
            return false;
        }
        self.stop_music();
        let Ok(c) = CString::new(path) else {
            return false;
        };
        unsafe {
            let m = Mix_LoadMUS(c.as_ptr());
            if m.is_null() {
                return false;
            }
            Mix_VolumeMusic(pct.clamp(0, 100) * 128 / 100);
            let ok = Mix_PlayMusic(m, if loops { -1 } else { 0 }) == 0;
            if ok {
                self.music = m;
            } else {
                Mix_FreeMusic(m);
            }
            ok
        }
    }
    pub fn stop_music(&mut self) {
        if !self.music.is_null() {
            unsafe {
                Mix_HaltMusic();
                Mix_FreeMusic(self.music);
            }
            self.music = std::ptr::null_mut();
        }
    }
    pub fn set_music_volume(&mut self, pct: i32) {
        if self.ok {
            unsafe {
                Mix_VolumeMusic(pct.clamp(0, 100) * 128 / 100);
            }
        }
    }
    pub fn music_playing(&self) -> bool {
        self.ok && unsafe { Mix_PlayingMusic() != 0 }
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        if self.ok {
            unsafe {
                if !self.music.is_null() {
                    Mix_HaltMusic();
                    Mix_FreeMusic(self.music);
                }
                for (_, chunk) in self.chunks.drain() {
                    Mix_FreeChunk(chunk);
                }
                Mix_CloseAudio();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_fit_pillarboxes_ultrawide_and_letterboxes_tall() {
        // 5120x1440 ultrawide: 4:3 content fills the height.
        assert_eq!(fit_aspect_rect(5120, 1440, 320, 240), (1600, 0, 1920, 1440));
        // 1600x1200 is already 4:3: fills exactly.
        assert_eq!(fit_aspect_rect(1600, 1200, 320, 240), (0, 0, 1600, 1200));
        // Tall window letterboxes vertically.
        assert_eq!(fit_aspect_rect(1000, 1000, 320, 240), (0, 125, 1000, 750));
    }
}
