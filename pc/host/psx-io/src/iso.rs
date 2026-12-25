//! ISO9660 lookup on the virtual host disc: names resolve straight to the
//! extents of the cooked assets registered by `voxide-host`.

pub const PVD_LBA: u32 = 16;
pub const SECTOR_WORDS: usize = 512;
pub const BYTES: usize = SECTOR_WORDS * 4;
pub type Sector = [u32; SECTOR_WORDS];
pub type Extent = (u32, u32);
pub const ROOT_SECTORS_MAX: u32 = 4;

pub const fn sectors(bytes: u32) -> u32 {
    (bytes + 2047) / 2048
}

pub fn as_bytes(sector: &Sector) -> &[u8; BYTES] {
    unsafe { &*(sector.as_ptr() as *const [u8; BYTES]) }
}

pub fn find_in_root(
    _sector: &mut Sector,
    _read: impl FnMut(u32, &mut Sector) -> bool,
    names: &[&str],
    out: &mut [Option<Extent>],
) -> bool {
    for (slot, name) in out.iter_mut().zip(names.iter()) {
        *slot = voxide_host::disc_find(name);
    }
    true
}

pub fn find_in_host_root(
    sector: &mut Sector,
    read: impl FnMut(u32, &mut Sector) -> bool,
    names: &[&str],
    out: &mut [Option<Extent>],
) -> bool {
    find_in_root(sector, read, names, out)
}

pub fn find(
    _sector: &mut Sector,
    _read: impl FnMut(u32, &mut Sector) -> bool,
    _from: Option<Extent>,
    _path: &[&str],
) -> Option<Extent> {
    None
}
