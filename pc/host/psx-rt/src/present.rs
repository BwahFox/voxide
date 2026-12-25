//! Host presentation: draws frames synchronously and presents at the display
//! start write; VBlank pacing uses the host clock.

use psx_gpu::display::DoubleBuffer;
use psx_hw::gpu::gp1;
pub use psx_tick::PresentCap;

static mut CAP: PresentCap = PresentCap::HZ30;

pub fn set_cap(cap: PresentCap) {
    unsafe { *core::ptr::addr_of_mut!(CAP) = cap }
}
pub fn cap() -> PresentCap {
    unsafe { *core::ptr::addr_of!(CAP) }
}
pub fn kick() {}
pub fn wait_slot_empty() {}
pub fn wait_flip() {}
pub fn wait_arena_free() {}
pub fn wait_idle() {}
pub fn is_slot_full() -> bool { false }
pub fn is_flip_pending() -> bool { false }

pub fn show(origin: (u16, u16)) {
    psx_io::gpu::write_display_control(gp1::display_start(origin.0 as u32, origin.1 as u32));
}
pub fn show_drawn(origin: (u16, u16)) {
    show(origin);
}
pub fn set_display_enabled(enabled: bool) {
    psx_io::gpu::write_display_control(gp1::display_enable(enabled));
}
pub fn cancel_flip() -> u32 { 0 }

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct PresentStats {
    pub kick_count: u32,
    pub thread_kick_count: u32,
    pub skip_count: u32,
    pub recovery_count: u32,
    pub slot_wait_vblanks: u32,
    pub arena_wait_vblanks: u32,
}
pub fn stats() -> PresentStats { PresentStats::default() }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Part {
    Final,
    More,
}

pub struct Presenter {
    frame_open: bool,
    clear: Option<(u8, u8, u8)>,
}

impl Presenter {
    pub fn new(clear: Option<(u8, u8, u8)>) -> Presenter {
        Presenter { frame_open: false, clear }
    }
    pub fn set_clear(&mut self, clear: Option<(u8, u8, u8)>) {
        self.clear = clear;
    }

    pub unsafe fn submit(&mut self, buffers: &mut DoubleBuffer, head: *const u32, part: Part) {
        if !self.frame_open {
            psx_io::gpu::write_commands(&buffers.draw_target_words());
            if let Some((r, g, b)) = self.clear {
                let (x, y) = buffers.draw_origin();
                let (w, h) = buffers.size();
                psx_io::gpu::write_commands(&[
                    psx_hw::gpu::gp0::fill_rect(r, g, b),
                    psx_hw::gpu::pack_xy(x, y),
                    psx_hw::gpu::pack_xy(w, h),
                ]);
            }
            self.frame_open = true;
        }
        unsafe {
            use psx_hw::dma::{CHCR_LINKED_LIST_TO_DEVICE, CHCR_START};
            psx_io::dma::start(
                psx_io::dma::Channel::Gpu,
                psx_io::dma::Transfer {
                    address: head as usize as u32,
                    size: 0,
                    control: CHCR_LINKED_LIST_TO_DEVICE & !CHCR_START | CHCR_START,
                },
            );
        }
        if part == Part::Final {
            self.frame_open = false;
            let display = buffers.begin_deferred_swap();
            psx_io::gpu::write_display_control(display);
            voxide_host::wait_next_vblank();
        }
    }

    pub fn begin_frame(&mut self, buffers: &DoubleBuffer) {
        psx_io::gpu::write_commands(&buffers.draw_target_words());
    }

    pub fn present_drawn(&mut self, buffers: &mut DoubleBuffer) {
        let display = buffers.begin_deferred_swap();
        psx_io::gpu::write_display_control(display);
        voxide_host::wait_next_vblank();
    }

    pub fn present_blocking(&mut self, buffers: &mut DoubleBuffer) {
        self.present_drawn(buffers);
    }
}

pub unsafe fn publish_raw(head: *const u32, display: u32) {
    unsafe {
        psx_io::dma::start(
            psx_io::dma::Channel::Gpu,
            psx_io::dma::Transfer {
                address: head as usize as u32,
                size: 0,
                control: psx_hw::dma::CHCR_LINKED_LIST_TO_DEVICE,
            },
        );
    }
    if display != 0 {
        psx_io::gpu::write_display_control(display);
    }
}
pub fn start() {}
