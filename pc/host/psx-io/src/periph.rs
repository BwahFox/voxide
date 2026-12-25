//! Zero-size peripheral ownership tokens.

use crate::controller_port::Port;
use crate::cd::Response;
use crate::dma;
use std::sync::atomic::{AtomicU16, Ordering};

macro_rules! token {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy)]
        pub struct $name { _private: () }
        impl $name {
            #[inline(always)]
            pub const unsafe fn steal() -> Self { Self { _private: () } }
        }
    };
}

token!(GpuDma);
token!(OrderingTableClearDma);
token!(MdecDma);
token!(SpuDma);
token!(Cd);
token!(ControllerPort);

impl OrderingTableClearDma {
    pub fn clear_table(&mut self, buf: &mut [u32]) -> bool {
        let Ok(words) = u16::try_from(buf.len()) else { return false; };
        if buf.is_empty() {
            return true;
        }
        let base = buf.as_mut_ptr() as usize as u32 & psx_hw::dma::linked_list::ADDRESS_MASK;
        let n = buf.len();
        buf[n - 1] = psx_hw::dma::linked_list::END;
        for i in (0..n - 1).rev() {
            buf[i] = base.wrapping_add((i as u32 + 1) * 4) & psx_hw::dma::linked_list::ADDRESS_MASK;
        }
        let _ = words;
        true
    }
}

impl SpuDma {
    pub fn write_blocks(&mut self, words: &[u32], block_words: u16) -> bool {
        let block = usize::from(block_words);
        if words.is_empty() || block == 0 || !words.len().is_multiple_of(block) {
            return false;
        }
        if words.len() / block > u16::MAX as usize {
            return false;
        }
        crate::host_spu::dma_write_words(words);
        true
    }
    pub fn write_counted(&mut self, words: &[u32], block_words: u16, block_count: u16) -> bool {
        if block_words == 0 || block_count == 0 || words.is_empty() {
            return false;
        }
        if words.len() < block_words as usize * block_count as usize {
            return false;
        }
        crate::host_spu::dma_write_words(&words[..block_words as usize * block_count as usize]);
        true
    }
}

impl Cd {
    pub fn try_command(&mut self, _command: u8, _params: &[u8], _spins: u32) -> Option<Response> {
        // Game disc: one data track.
        Some(Response::new(&[0x02, 0x01, 0x01, 0x00]))
    }
    pub fn command(&mut self, command: u8, params: &[u8]) -> Result<Response, crate::cd::CdError> {
        self.try_command(command, params, 0).ok_or(crate::cd::CdError)
    }
    pub fn try_status(&mut self, _spins: u32) -> Option<Response> {
        Some(Response::new(&[0x02]))
    }
    pub fn try_set_mode(&mut self, _mode: u8, _spins: u32) -> Option<Response> {
        Some(Response::new(&[0x02]))
    }
    pub fn try_unmute(&mut self, _spins: u32) -> Option<Response> {
        Some(Response::new(&[0x02]))
    }
    pub fn try_mute(&mut self, _spins: u32) -> Option<Response> {
        Some(Response::new(&[0x02]))
    }
    pub fn try_play_track(&mut self, _track: u8, _spins: u32) -> Option<Response> {
        Some(Response::new(&[0x02]))
    }
    pub fn try_command_until_complete(&mut self, command: u8, params: &[u8], _spins: u32) -> Option<Response> {
        self.try_command(command, params, 0)
    }
    pub fn try_pause_until_complete(&mut self, _spins: u32) -> bool { true }
    pub fn try_pause(&mut self, _spins: u32) -> Option<Response> { Some(Response::new(&[0x02])) }
    pub fn pause(&mut self) -> Result<Response, crate::cd::CdError> { Ok(Response::new(&[0x02])) }
    pub fn stop(&mut self) -> Result<Response, crate::cd::CdError> { Ok(Response::new(&[0x02])) }
}
