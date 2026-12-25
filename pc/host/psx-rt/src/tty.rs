//! Debug console: stdout on the host.

use std::io::Write;

pub const ENABLED: bool = true;

pub fn print(s: &str) {
    let _ = std::io::stdout().write_all(s.as_bytes());
}
pub fn println(s: &str) {
    let mut out = std::io::stdout();
    let _ = out.write_all(s.as_bytes());
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}
pub fn print_hex_u32(v: u32) {
    let _ = write!(std::io::stdout(), "{v:08X}");
}
