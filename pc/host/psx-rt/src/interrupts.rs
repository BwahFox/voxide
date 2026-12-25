//! VBlank clock backed by the host wall clock.

pub fn install_vblank_counter() {}
pub fn vblank_count() -> u32 { voxide_host::vblank_count() }
pub fn wait_vblank() { voxide_host::wait_next_vblank(); }
pub fn try_wait_vblank(_spins: u32) -> bool {
    voxide_host::wait_next_vblank();
    true
}
pub fn set_min_flip_vblanks(_v: u8) {}
pub fn min_flip_vblanks() -> u8 { 1 }
pub fn are_interrupts_enabled() -> bool { false }
pub fn declare_stack_safe_handler(_h: unsafe extern "C" fn()) {}
