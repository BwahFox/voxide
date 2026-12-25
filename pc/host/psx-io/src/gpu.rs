//! Host GPU port: GP0/GP1 command words feed the vendored PS1 GPU rasterizer;
//! a guarded display-start write also presents the current VRAM image to the
//! host window / screenshot sink.

use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use psx_hw::gpu::{gp0, gp1, GpuStat, DmaDirection, GP0, GP1, GPUREAD, GPUSTAT};
use voxide_ps1_gpu::gpu::{GP0_ADDR, GP1_ADDR};

static mut GPU: Option<voxide_ps1_gpu::Gpu> = None;

fn gpu() -> &'static mut voxide_ps1_gpu::Gpu {
    unsafe {
        let slot = &mut *addr_of_mut!(GPU);
        if slot.is_none() {
            let mut g = voxide_ps1_gpu::Gpu::new();
            let (scale, geometry, filter, wide) = voxide_host::enhance_config();
            g.set_pc_render(voxide_host::pc_renderer(), filter);
            g.set_enhanced(scale, geometry, filter, wide);
            *slot = Some(g);
        }
        slot.as_mut().unwrap_unchecked()
    }
}

pub fn push_gp0(word: u32) {
    let g = gpu();
    g.write32(GP0_ADDR, word);
    g.decay_busy(u64::MAX);
}

fn push_gp1(word: u32) {
    let g = gpu();
    g.write32(GP1_ADDR, word);
    g.decay_busy(u64::MAX);
}

fn present_now() {
    if voxide_host::pc_renderer() {
        let g = gpu();
        let display_y = g.display_area().y;
        voxide_host::present_pc_frame(g.pc_draws(), g.vram.words(), display_y);
        g.pc_clear_draws();
        let (scale, geometry, filter, wide) = voxide_host::enhance_config();
        g.set_pc_render(voxide_host::pc_renderer(), filter);
        g.set_enhanced(scale, geometry, filter, wide);
        voxide_pgxp::begin_frame();
        return;
    }
    let (rgba, w, h) = gpu().display_rgba8();
    voxide_host::present_frame(&rgba, w as usize, h as usize);
    // Apply any changed PC video settings after presenting this frame so the
    // currently drawn enhanced buffer is not cleared before it is shown; the
    // next frame's GPU commands use the new resolution/geometry/filter state.
    let (scale, geometry, filter, wide) = voxide_host::enhance_config();
    gpu().set_pc_render(voxide_host::pc_renderer(), filter);
    gpu().set_enhanced(scale, geometry, filter, wide);
    // The GPU has consumed this frame's primitives; start a fresh PGXP
    // vertex cache for the next frame's projections.
    voxide_pgxp::begin_frame();
}

/// Apply PC video settings (resolution, geometry correction, texture filter,
/// widescreen width) to the GPU before drawing the next frame. Safe to call
/// every frame; it only reallocates when the framebuffer size changes.
pub fn sync_enhanced_config() {
    let (scale, geometry, filter, wide) = voxide_host::enhance_config();
    let g = gpu();
    g.set_pc_render(voxide_host::pc_renderer(), filter);
    g.set_enhanced(scale, geometry, filter, wide);
}

pub const LOADING_FRAME: (u16, u16, u16, u16) = (0, 0, 320, 240);
const FRAME_GONE: u8 = 0;
const FRAME_LIVE: u8 = 1;
const FRAME_PENDING: u8 = 2;
static mut LOADING_FRAME_STATE: u8 = FRAME_GONE;

pub fn set_loading_frame_live() {
    unsafe { write_volatile(addr_of_mut!(LOADING_FRAME_STATE), FRAME_LIVE) }
}

pub fn loading_frame_live() -> bool {
    unsafe { read_volatile(addr_of!(LOADING_FRAME_STATE)) == FRAME_LIVE }
}

fn starts_in_loading_frame(word: u32) -> bool {
    let (x, y, w, h) = LOADING_FRAME;
    let (sx, sy) = (word & 0x3ff, (word >> 10) & 0x1ff);
    sx >= x as u32 && sx < (x + w) as u32 && sy >= y as u32 && sy < (y + h) as u32
}

pub fn note_queued_display_start(word: u32) {
    unsafe {
        if read_volatile(addr_of!(LOADING_FRAME_STATE)) == FRAME_LIVE {
            let next = if starts_in_loading_frame(word) {
                FRAME_GONE
            } else {
                FRAME_PENDING
            };
            write_volatile(addr_of_mut!(LOADING_FRAME_STATE), next);
        }
    }
}

pub fn loading_frame_pending() -> bool {
    unsafe { read_volatile(addr_of!(LOADING_FRAME_STATE)) == FRAME_PENDING }
}

pub fn settle_loading_frame() {
    unsafe {
        if read_volatile(addr_of!(LOADING_FRAME_STATE)) == FRAME_PENDING {
            write_volatile(addr_of_mut!(LOADING_FRAME_STATE), FRAME_GONE);
            clear_loading_frame();
        }
    }
}

pub fn clear_loading_frame() {
    let (x, y, w, h) = LOADING_FRAME;
    push_gp0(0x0200_0000);
    push_gp0(((y as u32) << 16) | x as u32);
    push_gp0(((h as u32) << 16) | w as u32);
}

/// Push one drawing or VRAM command word.
pub fn write_command(word: u32) {
    push_gp0(word);
}

pub fn write_commands3(words: [u32; 3]) {
    for w in words {
        push_gp0(w);
    }
}

pub fn write_commands(words: &[u32]) {
    for &w in words {
        push_gp0(w);
    }
}

pub fn write_commands_when_ready(words: &[u32]) {
    write_commands(words);
}

pub fn write_command_unguarded(word: u32) {
    push_gp0(word);
}

/// GP1 write. A display-start write (GP1 05h) is the host's present point.
pub fn write_display_control(word: u32) {
    if word >> 24 == 0x05 {
        // Loading-frame rule (kept for API parity with psx-io).
        unsafe {
            if read_volatile(addr_of!(LOADING_FRAME_STATE)) == FRAME_LIVE {
                let next = if starts_in_loading_frame(word) {
                    FRAME_GONE
                } else {
                    FRAME_GONE
                };
                write_volatile(addr_of_mut!(LOADING_FRAME_STATE), next);
            }
        }
    }
    push_gp1(word);
    if word >> 24 == 0x05 {
        present_now();
    }
}

pub fn write_display_controls<const N: usize>(words: [u32; N]) {
    for word in words {
        write_display_control(word);
    }
}

pub fn write_display_control_unguarded(word: u32) {
    push_gp1(word);
}

pub fn reset_keeping_display() {
    push_gp1(gp1::RESET_CMD_BUFFER);
    push_gp1(gp1::ACK_IRQ);
    push_gp1(gp1::dma_direction(0));
    for word in [
        0xe100_0000u32,
        0xe200_0000,
        0xe300_0000,
        0xe400_0000,
        0xe500_0000,
        0xe600_0000,
    ] {
        push_gp0(word);
    }
}

static mut FLIP_PACER: Option<fn()> = None;

pub fn set_flip_pacer(pacer: Option<fn()>) {
    unsafe { write_volatile(addr_of_mut!(FLIP_PACER), pacer) }
}

pub fn pace_flip() {
    unsafe {
        if let Some(pacer) = read_volatile(addr_of!(FLIP_PACER)) {
            pacer();
        }
    }
}

pub fn status() -> GpuStat {
    let raw = gpu().read32(GP1_ADDR).unwrap_or(0x1480_2000);
    GpuStat::from_bits_retain(raw)
}

pub fn read_data() -> u32 {
    gpu().read32(GP0_ADDR).unwrap_or(0)
}

pub fn wait_command_ready() {}

pub fn wait_dma_ready() {}

pub fn try_wait_command_ready(_spin_limit: u32) -> bool { true }

pub fn try_wait_dma_ready(_spin_limit: u32) -> bool { true }

pub fn signal_draw_done() {
    let list = draw_done_list();
    let words = unsafe {
        core::slice::from_raw_parts(list.add(1), psx_hw::gpu::gp0::DRAW_DONE_WORDS)
    };
    write_commands(words);
}

pub fn signal_draw_done_unguarded() {
    signal_draw_done();
}

static mut COMMAND_RESETS: u32 = 0;

pub fn command_reset_count() -> u32 {
    unsafe { read_volatile(addr_of!(COMMAND_RESETS)) }
}

static mut DRAW_DONE_LIST: [u32; 1 + psx_hw::gpu::gp0::DRAW_DONE_WORDS] = {
    let mut list = [0u32; 1 + psx_hw::gpu::gp0::DRAW_DONE_WORDS];
    list[0] = ((psx_hw::gpu::gp0::DRAW_DONE_WORDS as u32)
        << psx_hw::dma::linked_list::LENGTH_SHIFT)
        | psx_hw::dma::linked_list::END;
    let mut i = 0;
    while i < psx_hw::gpu::gp0::DRAW_DONE_WORDS {
        list[1 + i] = psx_hw::gpu::gp0::DRAW_DONE_SEQUENCE[i];
        i += 1;
    }
    list
};

pub fn draw_done_list() -> *const u32 {
    addr_of!(DRAW_DONE_LIST).cast::<u32>()
}

pub fn set_draw_done_scratch(x: u16, y: u16) {
    assert!(x.is_multiple_of(16) && x <= 1008 && y <= 504, "the scratch block must fit VRAM");
    let at = psx_hw::gpu::pack_xy(x, y);
    unsafe {
        let list = addr_of_mut!(DRAW_DONE_LIST).cast::<u32>();
        for fill in 0..3 {
            list.add(1 + 4 * fill + 2).write_volatile(at);
        }
    }
}

pub struct RecordingPause { _private: () }
pub fn pause_recording() -> RecordingPause { RecordingPause { _private: () } }

static mut GUARD: Option<fn()> = None;

pub fn set_direct_access_guard(f: fn()) {
    unsafe { write_volatile(addr_of_mut!(GUARD), Some(f)) }
}

pub fn arm_direct_access_guard() {}

pub fn run_direct_access_guard() {
    unsafe {
        if let Some(f) = read_volatile(addr_of!(GUARD)) {
            f();
        }
    }
}

pub fn begin_recording_raw(_buffer: *mut u32, _words: usize) {}
