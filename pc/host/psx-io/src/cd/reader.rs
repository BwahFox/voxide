//! Host CD sector reader: reads the virtual disc's 2048-byte sectors.

use super::wait::WaitTime;
use crate::periph::Cd;

pub const SECTOR_WORDS: usize = 512;
pub const DIAG_CD_ERROR: u8 = 0x05;
pub const DIAG_TIMEOUT: u8 = 0xff;
pub const DIAG_PARAM_STUCK: u8 = 0xfe;
pub const DIAG_PAUSE: u8 = 0xfd;
pub const DIAG_SITE_READ: u8 = 0xd0;
pub const DIAG_SITE_FIFO: u8 = 0xd1;

pub fn set_idle_hook(_hook: Option<fn()>) {}

pub struct SectorReader {
    cd: Cd,
    next_lba: Option<u32>,
    diag: [u8; 4],
}

impl SectorReader {
    pub const fn with_cd(cd: Cd) -> Self {
        Self {
            cd,
            next_lba: None,
            diag: [0; 4],
        }
    }

    #[deprecated(note = "use `SectorReader::with_cd` with the Cd token")]
    pub const fn new() -> Self {
        Self::with_cd(unsafe { Cd::steal() })
    }

    pub fn release(self) -> Cd {
        self.cd
    }

    pub fn cd_mut(&mut self) -> &mut Cd {
        &mut self.cd
    }

    pub fn diagnostics(&self) -> u32 {
        u32::from_be_bytes(self.diag)
    }

    pub fn clear_diagnostics(&mut self) {
        self.diag = [0; 4];
    }

    pub fn prepare(&mut self) -> bool {
        true
    }
    pub fn prepare_single_speed(&mut self) -> bool {
        true
    }
    pub fn prepare_mode(&mut self, _mode: u8) -> bool {
        true
    }
    pub fn set_filter(&mut self, _file: u8, _channel: u8) -> bool {
        true
    }
    pub fn unmute(&mut self) -> bool {
        true
    }

    pub fn start_read(&mut self, lba: u32) -> bool {
        self.next_lba = Some(lba);
        true
    }

    pub fn start_read_seek_first(&mut self, lba: u32, _seek: WaitTime) -> bool {
        self.start_read(lba)
    }

    pub fn start_read_seek_first_with(
        &mut self,
        lba: u32,
        _seek: WaitTime,
        _idle: &mut dyn FnMut(),
    ) -> bool {
        self.start_read(lba)
    }

    pub fn read_sector(&mut self, buffer: &mut [u32; SECTOR_WORDS]) -> bool {
        let Some(lba) = self.next_lba else { return false };
        let mut bytes = [0u8; 2048];
        if !voxide_host::disc_read_sector(lba, &mut bytes) {
            return false;
        }
        for (i, w) in buffer.iter_mut().enumerate() {
            let at = i * 4;
            *w = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        }
        self.next_lba = Some(lba.wrapping_add(1));
        true
    }

    pub fn try_read_sector(&mut self, buffer: &mut [u32; SECTOR_WORDS]) -> Result<bool, ()> {
        Ok(self.read_sector(buffer))
    }

    pub fn stop(&mut self) {
        self.next_lba = None;
    }

    pub fn read_at(&mut self, lba: u32, buffer: &mut [u32; SECTOR_WORDS]) -> bool {
        let mut bytes = [0u8; 2048];
        if !voxide_host::disc_read_sector(lba, &mut bytes) {
            return false;
        }
        for (i, w) in buffer.iter_mut().enumerate() {
            let at = i * 4;
            *w = u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        }
        true
    }

    pub fn find(
        &mut self,
        sector: &mut crate::iso::Sector,
        _from: Option<crate::iso::Extent>,
        _path: &[&str],
    ) -> Option<crate::iso::Extent> {
        crate::iso::find(sector, |lba, into| self.read_at(lba, into), None, _path)
    }

    pub fn stop_proved(&mut self) -> Result<(), PauseFailure> {
        self.stop();
        Ok(())
    }

    pub fn send_command(
        &mut self,
        _command: u8,
        _params: &[u8],
        _irq: u8,
        _wait: WaitTime,
    ) -> bool {
        true
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PauseFailure {
    code: u8,
}

impl PauseFailure {
    pub fn code(&self) -> u8 {
        self.code
    }
}
