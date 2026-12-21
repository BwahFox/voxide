//! PlayStation 1 memory-card image (`.mcd` / `.mcr`, 128 KiB) on the PC.
//!
//! The image format is the standard raw 1024-frame card the PS1 BIOS, PCSX and
//! every USB card-writer tool use; `psx-mc`'s `RamCard` + `Card` implement the
//! BIOS-visible filesystem, directory checksums, icons and the PMC1 container
//! exactly as the PS1 build does over SIO0.

use psx_mc::{
    Block, Card, Entry, Error as McError, RamCard, CARD_SIZE, DATA_BLOCKS, MAX_NAME_LEN,
};
use std::path::{Path, PathBuf};

/// A memory card backed by a file on the PC, or an all-zero blank card until
/// the file is written.
pub struct CardFile {
    pub path: PathBuf,
    pub dev: Box<RamCard>,
    pub present: bool,
}

impl CardFile {
    /// Open `path` as a memory card. A missing file is an unformatted blank
    /// card, matching the PS1's "no card / blank card" behavior; the file is
    /// created on the first successful save.
    pub fn open(path: impl Into<PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path,
                dev: Box::new(RamCard::new()),
                present: false,
            });
        }
        let bytes = std::fs::read(&path)?;
        if bytes.len() != CARD_SIZE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "{} is {} bytes; a PS1 memory card image must be exactly {} bytes (128 KiB)",
                    path.display(),
                    bytes.len(),
                    CARD_SIZE
                ),
            ));
        }
        let dev = RamCard::from_image(&bytes).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, "bad memory card image")
        })?;
        Ok(Self {
            path,
            dev: Box::new(dev),
            present: true,
        })
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        // Write through a sibling temp file so a crash never truncates a card.
        let tmp = self.path.with_extension("mcd.tmp");
        std::fs::write(&tmp, self.dev.image())?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    pub fn card(&mut self) -> Card<CardRef<'_>> {
        Card::new(CardRef(&mut *self.dev))
    }

    pub fn is_formatted(&mut self) -> Result<bool, McError> {
        self.card().is_formatted()
    }

    pub fn format(&mut self) -> Result<(), McError> {
        self.card().format()?;
        self.present = true;
        Ok(())
    }

    pub fn validate(&mut self) -> Result<(), McError> {
        self.card().validate_filesystem()
    }

    pub fn list(&mut self) -> Result<Vec<Entry>, McError> {
        let mut out = [ENTRY_BLANK; DATA_BLOCKS];
        let n = self.card().list(&mut out)?;
        Ok(out[..n].to_vec())
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, McError> {
        // The largest save this game writes fits in a few blocks; read in
        // chunks until BufferTooSmall stops being an issue.
        let blocks = match self.card().find(name.as_bytes())? {
            Some(first) => self.card().chain(first)?.len,
            None => return Err(McError::NotFound),
        };
        let cap = blocks * 8192;
        let mut buf = vec![0u8; cap.max(256)];
        loop {
            match self.card().read(name, &mut buf) {
                Ok(n) => {
                    buf.truncate(n);
                    return Ok(buf);
                }
                Err(McError::BufferTooSmall) => {
                    buf.resize(buf.len() * 2, 0);
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub fn write(&mut self, name: &str, title: &str, data: &[u8]) -> Result<(), McError> {
        let icon = crate::card_icon::grass_block();
        let mut c = self.card();
        crate::card_icon::write_in_place_with_icon(&mut c, name, title, data, &icon)?;
        self.present = true;
        Ok(())
    }

    pub fn delete(&mut self, name: &str) -> Result<(), McError> {
        self.card().delete(name)
    }

    pub fn free_blocks(&mut self) -> Result<usize, McError> {
        self.card().free_blocks()
    }
}

/// Borrowed card device handing out `&mut RamCard` as a `Block` for `Card`.
pub struct CardRef<'a>(pub &'a mut RamCard);

impl Block for CardRef<'_> {
    fn read_frame(&mut self, frame: u16, out: &mut [u8; psx_mc::FRAME_SIZE]) -> psx_mc::Result<()> {
        self.0.read_frame(frame, out)
    }
    fn write_frame(&mut self, frame: u16, data: &[u8; psx_mc::FRAME_SIZE]) -> psx_mc::Result<()> {
        self.0.write_frame(frame, data)
    }
}

pub const ENTRY_BLANK: Entry = Entry {
    name: [0; MAX_NAME_LEN + 1],
    name_len: 0,
    blocks: 0,
};

/// A new formatted 128 KiB card image.
pub fn new_formatted_image() -> [u8; CARD_SIZE] {
    let mut dev = RamCard::new();
    {
        let mut c = Card::new(CardRef(&mut dev));
        c.format().expect("format blank RAM card");
    }
    *dev.image()
}

/// Write a preformatted blank card to `path`.
pub fn create_blank_card(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, new_formatted_image())
}

/// Default card location used when `--card` is not given:
/// `$VOXIDE_CARD`, else `$XDG_DATA_HOME/voxide-pc/memorycard.mcd`, else
/// `~/.local/share/voxide-pc/memorycard.mcd` (or `%APPDATA%\voxide-pc\...`).
pub fn default_card_path() -> PathBuf {
    if let Ok(p) = std::env::var("VOXIDE_CARD") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Ok(x) = std::env::var("XDG_DATA_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("voxide-pc").join("memorycard.mcd");
        }
    }
    if let Ok(a) = std::env::var("APPDATA") {
        if !a.is_empty() {
            return PathBuf::from(a).join("voxide-pc").join("memorycard.mcd");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("voxide-pc")
        .join("memorycard.mcd")
}
