//! Windows 98 (Win9x) platform backend for the VoXide PC port.
//!
//! Drop-in replacement for the Linux/SDL2 `pc/src/sdl.rs` module: one GDI
//! window with StretchDIBits presentation of the PS1 software framebuffer,
//! Win32 keyboard/mouse events, and a silent Mixer stub (the game itself is
//! unchanged; PS1 software renderer is selected by `legacy-win98` defaults).
//! Written against Win32 APIs that exist on Windows 98; build with rust9x.

#![allow(dead_code, non_snake_case)]
use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_void};
use std::sync::Mutex;

pub type HWND = *mut c_void;
pub type HINSTANCE = *mut c_void;
pub type HDC = *mut c_void;
pub type HGDIOBJ = *mut c_void;
pub type HBRUSH = *mut c_void;
pub type HCURSOR = *mut c_void;
pub type HMENU = *mut c_void;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type UINT = u32;
pub type DWORD = u32;
pub type WORD = u16;
pub type LONG = i32;
pub type BOOL = i32;
pub type ATOM = u16;
pub type WNDPROC = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
struct POINT {
    x: i32,
    y: i32,
}
#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: UINT,
    wParam: WPARAM,
    lParam: LPARAM,
    time: DWORD,
    pt: POINT,
}
#[repr(C)]
struct WNDCLASSA {
    style: UINT,
    lpfnWndProc: Option<WNDPROC>,
    cbClsExtra: c_int,
    cbWndExtra: c_int,
    hInstance: HINSTANCE,
    hIcon: HGDIOBJ,
    hCursor: HGDIOBJ,
    hbrBackground: HBRUSH,
    lpszMenuName: *const c_char,
    lpszClassName: *const c_char,
}
#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: DWORD,
    biWidth: LONG,
    biHeight: LONG,
    biPlanes: WORD,
    biBitCount: WORD,
    biCompression: DWORD,
    biSizeImage: DWORD,
    biXPelsPerMeter: LONG,
    biYPelsPerMeter: LONG,
    biClrUsed: DWORD,
    biClrImportant: DWORD,
}
#[repr(C)]
struct BITMAPINFO {
    bmiHeader: BITMAPINFOHEADER,
    bmiColors: [DWORD; 1],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassA(lpWndClass: *const WNDCLASSA) -> ATOM;
    fn CreateWindowExA(
        dwExStyle: DWORD,
        lpClassName: *const c_char,
        lpWindowName: *const c_char,
        dwStyle: DWORD,
        X: c_int,
        Y: c_int,
        nWidth: c_int,
        nHeight: c_int,
        hWndParent: HWND,
        hMenu: HMENU,
        hInstance: HINSTANCE,
        lpParam: *mut c_void,
    ) -> HWND;
    fn DestroyWindow(hWnd: HWND) -> BOOL;
    fn ShowWindow(hWnd: HWND, nCmdShow: c_int) -> BOOL;
    fn UpdateWindow(hWnd: HWND) -> BOOL;
    fn DefWindowProcA(hWnd: HWND, msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    fn SetWindowTextA(hWnd: HWND, lpString: *const c_char) -> BOOL;
    fn MoveWindow(hWnd: HWND, X: c_int, Y: c_int, nWidth: c_int, nHeight: c_int, bRepaint: BOOL) -> BOOL;
    fn GetClientRect(hWnd: HWND, lpRect: *mut RECT) -> BOOL;
    fn AdjustWindowRect(lpRect: *mut RECT, dwStyle: DWORD, bMenu: BOOL) -> BOOL;
    fn GetSystemMetrics(nIndex: c_int) -> c_int;
    fn GetDC(hWnd: HWND) -> HDC;
    fn ReleaseDC(hWnd: HWND, hDC: HDC) -> c_int;
    fn PeekMessageA(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: UINT, wMsgFilterMax: UINT, wRemoveMsg: UINT) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageA(lpMsg: *const MSG) -> LRESULT;
    fn LoadCursorA(hInstance: HINSTANCE, lpCursorName: *const c_char) -> HCURSOR;
    fn ShowCursor(bShow: BOOL) -> c_int;
    fn SetCursorPos(X: c_int, Y: c_int) -> BOOL;
    fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
    fn ScreenToClient(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    fn ClientToScreen(hWnd: HWND, lpPoint: *mut POINT) -> BOOL;
    fn GetKeyState(nVirtKey: c_int) -> i16;
    fn SetCapture(hWnd: HWND) -> HWND;
    fn ReleaseCapture() -> BOOL;
    fn GetForegroundWindow() -> HWND;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateSolidBrush(color: DWORD) -> HBRUSH;
    fn DeleteObject(ho: HGDIOBJ) -> BOOL;
    fn SetStretchBltMode(hdc: HDC, iMode: c_int) -> c_int;
    fn StretchDIBits(
        hdc: HDC,
        xDest: c_int,
        yDest: c_int,
        wDest: c_int,
        hDest: c_int,
        xSrc: c_int,
        ySrc: c_int,
        wSrc: c_int,
        hSrc: c_int,
        lpBits: *const c_void,
        lpbmi: *const BITMAPINFO,
        iUsage: UINT,
        rop: DWORD,
    ) -> c_int;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleA(lpModuleName: *const c_char) -> HINSTANCE;
    fn GetLastError() -> DWORD;
    fn GetTickCount() -> DWORD;
    fn Sleep(dwMilliseconds: DWORD);
}

// Win32 constants.
const WS_OVERLAPPED: DWORD = 0x0000_0000;
const WS_CAPTION: DWORD = 0x00C0_0000;
const WS_SYSMENU: DWORD = 0x0008_0000;
const WS_MINIMIZEBOX: DWORD = 0x0002_0000;
const WS_VISIBLE: DWORD = 0x1000_0000;
const SW_SHOW: c_int = 5;
const SM_CXSCREEN: c_int = 0;
const SM_CYSCREEN: c_int = 1;
const PM_REMOVE: UINT = 1;
const IDC_ARROW: *const c_char = 32512 as *const c_char;
const WM_DESTROY: UINT = 0x0002;
const WM_SIZE: UINT = 0x0005;
const WM_CLOSE: UINT = 0x0010;
const WM_ERASEBKGND: UINT = 0x0014;
const WM_SETCURSOR: UINT = 0x0020;
const WM_KEYDOWN: UINT = 0x0100;
const WM_KEYUP: UINT = 0x0101;
const WM_CHAR: UINT = 0x0102;
const WM_MOUSEMOVE: UINT = 0x0200;
const WM_LBUTTONDOWN: UINT = 0x0201;
const WM_LBUTTONUP: UINT = 0x0202;
const WM_RBUTTONDOWN: UINT = 0x0204;
const WM_RBUTTONUP: UINT = 0x0205;
const WM_MOUSEWHEEL: UINT = 0x020A;
const DIB_RGB_COLORS: UINT = 0;
const SRCCOPY: DWORD = 0x00CC_0020;
const COLORONCOLOR: c_int = 3;

const VK_SHIFT: c_int = 0x10;
const VK_CONTROL: c_int = 0x11;
const MK_LBUTTON: WPARAM = 0x0001;
const MK_RBUTTON: WPARAM = 0x0002;

// MSVCRT shipped with Windows 98 predates C99 round(); Rust std and the PC
// host code call these. Keep the C names so the rust9x MSVC link finds them.
#[no_mangle]
pub extern "C" fn round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    if x >= 0.0 { (x + 0.5).floor() } else { (x - 0.5).ceil() }
}
#[no_mangle]
pub extern "C" fn roundf(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    if x >= 0.0 { (x + 0.5).floor() } else { (x - 0.5).ceil() }
}

// ---- SDL-compatible public constants -------------------------------------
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

// SDL2 scancode values kept for the host's key-binding tables.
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
pub const SC_TAB: i32 = 43;
pub const SC_SPACE: i32 = 44;
pub const SC_MINUS: i32 = 45;
pub const SC_EQUALS: i32 = 46;
pub const SC_LEFTBRACKET: i32 = 47;
pub const SC_RIGHTBRACKET: i32 = 48;
pub const SC_BACKSLASH: i32 = 49;
pub const SC_SEMICOLON: i32 = 51;
pub const SC_APOSTROPHE: i32 = 52;
pub const SC_GRAVE: i32 = 53;
pub const SC_COMMA: i32 = 54;
pub const SC_PERIOD: i32 = 55;
pub const SC_SLASH: i32 = 56;
pub const SC_CAPSLOCK: i32 = 57;
pub const SC_F1: i32 = 58;
pub const SC_F2: i32 = 59;
pub const SC_F3: i32 = 60;
pub const SC_F4: i32 = 61;
pub const SC_F5: i32 = 62;
pub const SC_F6: i32 = 63;
pub const SC_F7: i32 = 64;
pub const SC_F8: i32 = 65;
pub const SC_F9: i32 = 66;
pub const SC_F10: i32 = 67;
pub const SC_F11: i32 = 68;
pub const SC_F12: i32 = 69;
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

#[derive(Clone, Debug)]
pub enum Event {
    Quit,
    Key { sc: i32, down: bool, shift: bool, ctrl: bool },
    Text(char),
    MouseMove { dx: i32, dy: i32, x: i32, y: i32 },
    MouseButton { button: u8, down: bool },
    Wheel { y: i32 },
}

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

static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
static mut CLIENT_W: i32 = 0;
static mut CLIENT_H: i32 = 0;
static mut LAST_MX: i32 = 0;
static mut LAST_MY: i32 = 0;
static mut REL_MOUSE: bool = false;
static mut CURSOR_SHOWN: bool = true;
static mut CLASS_REGISTERED: bool = false;

fn push_event(ev: Event) {
    if let Ok(mut q) = EVENTS.lock() {
        q.push(ev);
    }
}

fn map_vk(vk: i32) -> i32 {
    match vk {
        0x41..=0x5A => SC_A + (vk - 0x41),
        0x31..=0x39 => SC_1 + (vk - 0x31),
        0x30 => SC_0,
        0x0D => SC_RETURN,
        0x1B => SC_ESCAPE,
        0x08 => SC_BACKSPACE,
        0x09 => SC_TAB,
        0x20 => SC_SPACE,
        0xBD => SC_MINUS,
        0xBB => SC_EQUALS,
        0xDB => SC_LEFTBRACKET,
        0xDD => SC_RIGHTBRACKET,
        0xDC => SC_BACKSLASH,
        0xBA => SC_SEMICOLON,
        0xDE => SC_APOSTROPHE,
        0xC0 => SC_GRAVE,
        0xBC => SC_COMMA,
        0xBE => SC_PERIOD,
        0xBF => SC_SLASH,
        0x14 => SC_CAPSLOCK,
        0x70..=0x7B => SC_F1 + (vk - 0x70),
        0x2E => SC_DELETE,
        0x25 => SC_LEFT,
        0x26 => SC_UP,
        0x27 => SC_RIGHT,
        0x28 => SC_DOWN,
        0xA2 => SC_LCTRL,
        0xA0 => SC_LSHIFT,
        0xA4 => SC_LALT,
        0xA3 => SC_RCTRL,
        0xA1 => SC_RSHIFT,
        0xA5 => SC_RALT,
        _ => -1,
    }
}

fn map_vk_name(sc: i32) -> String {
    match sc {
        SC_A..=SC_Z => ((b'A' + (sc - SC_A) as u8) as char).to_string(),
        SC_1..=SC_9 => ((b'1' + (sc - SC_1) as u8) as char).to_string(),
        SC_0 => "0".to_string(),
        SC_RETURN => "ENTER".to_string(),
        SC_ESCAPE => "ESCAPE".to_string(),
        SC_BACKSPACE => "BACKSPACE".to_string(),
        SC_TAB => "TAB".to_string(),
        SC_SPACE => "SPACE".to_string(),
        SC_DELETE => "DELETE".to_string(),
        SC_UP => "UP".to_string(),
        SC_DOWN => "DOWN".to_string(),
        SC_LEFT => "LEFT".to_string(),
        SC_RIGHT => "RIGHT".to_string(),
        SC_LSHIFT | SC_RSHIFT => "SHIFT".to_string(),
        SC_LCTRL | SC_RCTRL => "CTRL".to_string(),
        SC_LALT | SC_RALT => "ALT".to_string(),
        SC_F1..=SC_F12 => format!("F{}", sc - SC_F1 + 1),
        SC_MINUS => "-".to_string(),
        SC_EQUALS => "=".to_string(),
        SC_LEFTBRACKET => "[".to_string(),
        SC_RIGHTBRACKET => "]".to_string(),
        SC_BACKSLASH => "\\".to_string(),
        SC_SEMICOLON => ";".to_string(),
        SC_APOSTROPHE => "'".to_string(),
        SC_GRAVE => "`".to_string(),
        SC_COMMA => ",".to_string(),
        SC_PERIOD => ".".to_string(),
        SC_SLASH => "/".to_string(),
        _ => format!("KEY{}", sc),
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE | WM_DESTROY => {
            push_event(Event::Quit);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            let w = (lparam & 0xffff) as i16 as i32;
            let h = ((lparam >> 16) & 0xffff) as i16 as i32;
            if w > 0 && h > 0 {
                CLIENT_W = w;
                CLIENT_H = h;
            }
            0
        }
        WM_SETCURSOR => {
            if !CURSOR_SHOWN {
                ShowCursor(0);
            }
            DefWindowProcA(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_KEYUP => {
            let sc = map_vk(wparam as i32);
            if sc >= 0 {
                let shift = (GetKeyState(VK_SHIFT) as u16 & 0x8000) != 0;
                let ctrl = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                push_event(Event::Key { sc, down: msg == WM_KEYDOWN, shift, ctrl });
            }
            0
        }
        WM_CHAR => {
            let c = wparam as u32;
            if c >= 0x20 && c <= 0x7e {
                push_event(Event::Text(c as u8 as char));
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xffff) as i16 as i32;
            let y = ((lparam >> 16) & 0xffff) as i16 as i32;
            if REL_MOUSE {
                let cx = CLIENT_W / 2;
                let cy = CLIENT_H / 2;
                let dx = x - cx;
                let dy = y - cy;
                if dx != 0 || dy != 0 {
                    let mut pt = POINT { x: cx, y: cy };
                    ClientToScreen(hwnd, &mut pt);
                    SetCursorPos(pt.x, pt.y);
                    push_event(Event::MouseMove { dx, dy, x: cx, y: cy });
                }
                LAST_MX = cx;
                LAST_MY = cy;
            } else {
                let dx = x - LAST_MX;
                let dy = y - LAST_MY;
                LAST_MX = x;
                LAST_MY = y;
                push_event(Event::MouseMove { dx, dy, x, y });
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            push_event(Event::MouseButton { button: 1, down: msg == WM_LBUTTONDOWN });
            if msg == WM_LBUTTONDOWN {
                if wparam & MK_LBUTTON != 0 { SetCapture(hwnd); }
            } else {
                ReleaseCapture();
            }
            0
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP => {
            push_event(Event::MouseButton { button: 3, down: msg == WM_RBUTTONDOWN });
            if msg == WM_RBUTTONDOWN {
                if wparam & MK_RBUTTON != 0 { SetCapture(hwnd); }
            } else {
                ReleaseCapture();
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (((wparam >> 16) & 0xffff) as i16 as i32) / 120;
            push_event(Event::Wheel { y: delta });
            0
        }
        _ => DefWindowProcA(hwnd, msg, wparam, lparam),
    }
}

pub struct Sdl {
    hwnd: HWND,
    w: usize,
    h: usize,
    aspect_w: usize,
    aspect_h: usize,
    window_scale: usize,
    headless: bool,
}
unsafe impl Send for Sdl {}

impl Sdl {
    pub fn new(title: &str, w: usize, h: usize, headless: bool) -> Result<Self, String> {
        Self::new_scaled(title, w, h, headless, 3)
    }

    pub fn new_scaled(
        title: &str,
        w: usize,
        h: usize,
        headless: bool,
        scale: usize,
    ) -> Result<Self, String> {
        let scale = scale.max(1);
        if headless {
            return Ok(Self {
                hwnd: std::ptr::null_mut(),
                w,
                h,
                aspect_w: w.max(1),
                aspect_h: h.max(1),
                window_scale: scale,
                headless: true,
            });
        }
        unsafe {
            let inst = GetModuleHandleA(std::ptr::null());
            if inst.is_null() {
                return Err(format!("GetModuleHandleA failed ({})", GetLastError()));
            }
            let class_name = b"VoXideWin98\0";
            if !CLASS_REGISTERED {
                let wc = WNDCLASSA {
                    style: 0,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: inst,
                    hIcon: std::ptr::null_mut(),
                    hCursor: LoadCursorA(std::ptr::null_mut(), IDC_ARROW),
                    hbrBackground: CreateSolidBrush(0),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr() as *const c_char,
                };
                if RegisterClassA(&wc) == 0 {
                    return Err(format!("RegisterClassA failed ({})", GetLastError()));
                }
                CLASS_REGISTERED = true;
            }
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let cw = (w * scale) as i32;
            let ch = (h * scale) as i32;
            let mut rc = RECT { left: 0, top: 0, right: cw, bottom: ch };
            AdjustWindowRect(&mut rc, style, 0);
            let ww = rc.right - rc.left;
            let wh = rc.bottom - rc.top;
            let sx = GetSystemMetrics(SM_CXSCREEN);
            let sy = GetSystemMetrics(SM_CYSCREEN);
            let x = ((sx - ww) / 2).max(0);
            let y = ((sy - wh) / 2).max(0);
            let title_c = CString::new(title).unwrap_or_else(|_| CString::new("VoXide Deluxe").unwrap());
            let hwnd = CreateWindowExA(
                0,
                class_name.as_ptr() as *const c_char,
                title_c.as_ptr(),
                style | WS_VISIBLE,
                x,
                y,
                ww,
                wh,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return Err(format!("CreateWindowExA failed ({})", GetLastError()));
            }
            CLIENT_W = cw;
            CLIENT_H = ch;
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);
            Ok(Self {
                hwnd,
                w,
                h,
                aspect_w: w.max(1),
                aspect_h: h.max(1),
                window_scale: scale,
                headless: false,
            })
        }
    }

    pub fn new_gl(
        _title: &str,
        _w: usize,
        _h: usize,
        _scale: usize,
        _hidden: bool,
    ) -> Result<Self, String> {
        Err("OpenGL renderer disabled on Windows 98 (PS1 software renderer)".into())
    }

    pub fn has_gl(&self) -> bool {
        false
    }
    pub fn gl_proc_address(_name: &str) -> *const c_void {
        std::ptr::null()
    }
    pub fn drawable_size(&self) -> (i32, i32) {
        self.window_size()
    }
    pub fn gl_swap_window(&self) {}
    pub fn gl_make_current(&self) {}

    pub fn auto_scale(w: usize, h: usize) -> usize {
        unsafe {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            if sw > 0 && sh > 0 && w > 0 && h > 0 {
                let sx = (sw as f32 * 0.90) / w as f32;
                let sy = (sh as f32 * 0.90) / h as f32;
                return (sx.min(sy).floor() as i32).clamp(1, 16) as usize;
            }
        }
        2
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
        if !self.headless && !self.hwnd.is_null() {
            self.set_window_scale(self.window_scale);
        }
    }
    pub fn window_scale(&self) -> usize {
        self.window_scale
    }
    pub fn set_window_scale(&mut self, scale: usize) {
        if self.headless || self.hwnd.is_null() {
            return;
        }
        let s = scale.clamp(1, 16);
        self.window_scale = s;
        unsafe {
            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let cw = (self.w * s) as i32;
            let ch = (self.w * s * self.aspect_h / self.aspect_w) as i32;
            let mut rc = RECT { left: 0, top: 0, right: cw, bottom: ch.max(1) };
            AdjustWindowRect(&mut rc, style, 0);
            let ww = rc.right - rc.left;
            let wh = rc.bottom - rc.top;
            let sx = GetSystemMetrics(SM_CXSCREEN);
            let sy = GetSystemMetrics(SM_CYSCREEN);
            let x = ((sx - ww) / 2).max(0);
            let y = ((sy - wh) / 2).max(0);
            MoveWindow(self.hwnd, x, y, ww, wh, 1);
        }
    }
    pub fn set_fullscreen(&mut self, _on: bool) {}
    pub fn apply_display(&mut self, scale_pref: u8, fullscreen: bool) {
        self.set_fullscreen(fullscreen);
        if !fullscreen {
            self.set_window_scale(Self::scale_value(scale_pref, self.w, self.h));
        }
    }
    pub fn set_title(&mut self, title: &str) {
        if !self.hwnd.is_null() {
            if let Ok(c) = CString::new(title) {
                unsafe { SetWindowTextA(self.hwnd, c.as_ptr()) };
            }
        }
    }
    pub fn set_scale_quality(_quality: u8) {}

    pub fn present(&mut self, pixels: &[u32]) {
        let (w, h) = (self.w, self.h);
        self.present_sized(pixels, w, h);
    }
    pub fn present_sized(&mut self, pixels: &[u32], w: usize, h: usize) {
        if self.headless || self.hwnd.is_null() || w == 0 || h == 0 || pixels.len() < w * h {
            return;
        }
        unsafe {
            let (cw, ch) = (CLIENT_W.max(1), CLIENT_H.max(1));
            let (dx, dy, dw, dh) = fit_aspect_rect(cw, ch, self.aspect_w, self.aspect_h);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: core::mem::size_of::<BITMAPINFOHEADER>() as DWORD,
                    biWidth: w as LONG,
                    biHeight: -(h as LONG),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: 0,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [0],
            };
            let hdc = GetDC(self.hwnd);
            if hdc.is_null() {
                return;
            }
            SetStretchBltMode(hdc, COLORONCOLOR);
            StretchDIBits(
                hdc,
                dx,
                dy,
                dw,
                dh,
                0,
                0,
                w as c_int,
                h as c_int,
                pixels.as_ptr() as *const c_void,
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(self.hwnd, hdc);
        }
    }

    pub fn poll_events(&mut self) -> Vec<Event> {
        unsafe {
            let mut msg = core::mem::zeroed::<MSG>();
            while PeekMessageA(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageA(&msg);
            }
        }
        if let Ok(mut q) = EVENTS.lock() {
            core::mem::take(&mut *q)
        } else {
            Vec::new()
        }
    }
    pub fn delay(ms: u32) {
        unsafe { Sleep(ms as DWORD) };
    }
    pub fn ticks() -> u32 {
        unsafe { GetTickCount() }
    }
    pub fn set_relative_mouse(&self, on: bool) {
        unsafe {
            REL_MOUSE = on;
            if on && !self.hwnd.is_null() {
                let mut pt = POINT { x: CLIENT_W / 2, y: CLIENT_H / 2 };
                ClientToScreen(self.hwnd, &mut pt);
                SetCursorPos(pt.x, pt.y);
                LAST_MX = CLIENT_W / 2;
                LAST_MY = CLIENT_H / 2;
            }
        }
    }
    pub fn show_cursor(&self, on: bool) {
        unsafe {
            if CURSOR_SHOWN != on {
                ShowCursor(if on { 1 } else { 0 });
                CURSOR_SHOWN = on;
            }
        }
    }
    pub fn window_size(&self) -> (i32, i32) {
        if self.hwnd.is_null() {
            return (0, 0);
        }
        unsafe { (CLIENT_W, CLIENT_H) }
    }
    pub fn mouse_state(&self) -> (i32, i32) {
        if self.hwnd.is_null() {
            return (0, 0);
        }
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut pt) != 0 {
                ScreenToClient(self.hwnd, &mut pt);
                return (pt.x, pt.y);
            }
        }
        (0, 0)
    }
    pub fn key_name(scancode: i32) -> String {
        map_vk_name(scancode)
    }
    pub fn mouse_delta(&self) -> (i32, i32) {
        (0, 0)
    }
    pub fn start_text_input(&self) {}
    pub fn stop_text_input(&self) {}
    pub fn poll_pad(&mut self) -> PadRaw {
        PadRaw::default()
    }
}

impl Drop for Sdl {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                DestroyWindow(self.hwnd);
                if !CURSOR_SHOWN {
                    ShowCursor(1);
                    CURSOR_SHOWN = true;
                }
            }
        }
    }
}

/// Silent audio backend on the first Windows 98 pass. Keeping `ok = false`
/// makes the host skip WAV generation/playback; audio can be added with
/// WinMM waveOut later without touching the game.
pub struct Mixer {
    pub ok: bool,
    pub volume: i32,
    chunks: HashMap<String, ()>,
}
impl Mixer {
    pub fn new() -> Self {
        Self { ok: false, volume: 100, chunks: HashMap::new() }
    }
    pub fn set_volume(&mut self, pct: i32) {
        self.volume = pct.clamp(0, 100);
    }
    pub fn play_wav(&mut self, _key: &str, _path: &str) {}
    pub fn play_wav_volume_on_loops(&mut self, _c: i32, _key: &str, _path: &str, _v: i32, _loops: bool) {}
    pub fn play_wav_volume_on(&mut self, _c: i32, _key: &str, _path: &str, _v: i32) {}
    pub fn play_wav_volume(&mut self, _key: &str, _path: &str, _v: i32) {}
    pub fn halt_channel(&self, _c: i32) {}
    pub fn stop_all(&self) {}
    pub fn play_music_file(&mut self, _path: &str, _pct: i32, _loops: bool) -> bool { false }
    pub fn stop_music(&mut self) {}
    pub fn set_music_volume(&mut self, _pct: i32) {}
    pub fn music_playing(&self) -> bool { false }
}
