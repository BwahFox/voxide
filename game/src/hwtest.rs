//! VoXide hardware test disc (`hwtest` feature): a small autonomous suite for
//! real-console checks, with every test's progress and result shown as QR text
//! so a capture-card recording can be decoded without a serial cable.

use crate::save::Outcome;
use crate::screen;
use crate::*;
use psx_font::FontAtlas;
use psx_gpu as gpu;
use psx_rt::interrupts;
use qrcodegen_no_heap::{QrCode, QrCodeEcc, Version};

const QR_MAX: Version = Version::new(12);
const QR_BUF: usize = QR_MAX.buffer_len();
static mut QR_TEMP: [u8; QR_BUF] = [0; QR_BUF];
static mut QR_OUT: [u8; QR_BUF] = [0; QR_BUF];
static mut QR_MODS: [u8; QR_BUF] = [0; QR_BUF];

const LINE_CAP: usize = 192;
#[derive(Copy, Clone)]
struct Line {
    bytes: [u8; LINE_CAP],
    len: usize,
}
impl Line {
    const fn new() -> Self {
        Self { bytes: [0; LINE_CAP], len: 0 }
    }
    fn push(&mut self, s: &str) {
        for &b in s.as_bytes() {
            if self.len < LINE_CAP {
                self.bytes[self.len] = b;
                self.len += 1;
            }
        }
    }
    fn dec(&mut self, v: u32) {
        let mut digits = [0u8; 10];
        let mut n = 0usize;
        let mut x = v;
        if x == 0 {
            self.push("0");
            return;
        }
        while x > 0 && n < digits.len() {
            digits[n] = b'0' + (x % 10) as u8;
            x /= 10;
            n += 1;
        }
        while n > 0 {
            n -= 1;
            let b = digits[n];
            if self.len < LINE_CAP {
                self.bytes[self.len] = b;
                self.len += 1;
            }
        }
    }
    fn dec_i(&mut self, v: i32) {
        if v < 0 {
            self.push("-");
            self.dec(v.wrapping_neg() as u32);
        } else {
            self.dec(v as u32);
        }
    }
    fn hex(&mut self, v: u32, n: usize) {
        const H: &[u8; 16] = b"0123456789ABCDEF";
        let mut shift = (n as i32 - 1) * 4;
        let mut i = 0usize;
        while i < n {
            let b = H[((v >> shift) & 0xF) as usize];
            if self.len < LINE_CAP {
                self.bytes[self.len] = b;
                self.len += 1;
            }
            shift -= 4;
            i += 1;
        }
    }
    fn as_str(&self) -> &str {
        unsafe { core::str::from_utf8_unchecked(&self.bytes[..self.len]) }
    }
    fn clear(&mut self) {
        self.len = 0;
    }
}
static mut DETAILS: [Line; 6] = [const { Line::new() }; 6];

fn draw_qr(text: &str, top: i16) -> bool {
    let temp = unsafe { &mut *core::ptr::addr_of_mut!(QR_TEMP) };
    let out = unsafe { &mut *core::ptr::addr_of_mut!(QR_OUT) };
    let Ok(qr) = QrCode::encode_text(
        text,
        temp,
        out,
        QrCodeEcc::Medium,
        Version::new(1),
        QR_MAX,
        None,
        true,
    ) else {
        return false;
    };
    let size = qr.size() as usize;
    let mods = unsafe { &mut *core::ptr::addr_of_mut!(QR_MODS) };
    mods.fill(0);
    let mut y = 0usize;
    while y < size {
        let mut x = 0usize;
        while x < size {
            if qr.get_module(x as i32, y as i32) {
                let bit = y * size + x;
                mods[bit >> 3] |= 1 << (bit & 7);
            }
            x += 1;
        }
        y += 1;
    }
    let quiet = 4usize;
    let total_mods = size + quiet * 2;
    let max_h = 196i16;
    let scale = (max_h / total_mods as i16).max(1);
    let total = total_mods as i16 * scale;
    let left = (320 - total) / 2;
    let qtop = top;
    gpu::draw_rect_flat(left, qtop, total as u16, total as u16, 255, 255, 255);
    let data_left = left + quiet as i16 * scale;
    let data_top = qtop + quiet as i16 * scale;
    let mut yy = 0usize;
    while yy < size {
        let mut xx = 0usize;
        while xx < size {
            while xx < size && !(mods[(yy * size + xx) >> 3] & (1 << ((yy * size + xx) & 7)) != 0) {
                xx += 1;
            }
            let first = xx;
            while xx < size && (mods[(yy * size + xx) >> 3] & (1 << ((yy * size + xx) & 7)) != 0) {
                xx += 1;
            }
            if first < xx {
                gpu::draw_rect_flat(
                    data_left + first as i16 * scale,
                    data_top + yy as i16 * scale,
                    ((xx - first) as i16 * scale) as u16,
                    scale as u16,
                    0,
                    0,
                    0,
                );
            }
        }
        yy += 1;
    }
    true
}

fn present_page(
    fb: &mut screen::Screen,
    font: &FontAtlas,
    head: &str,
    foot: &str,
    qr_text: &str,
) {
    gpu::draw_rect_flat(0, 0, crate::screen_w() as u16, 240, 12, 14, 22);
    font.draw_text(4, 2, head, (232, 236, 244));
    let ok = draw_qr(qr_text, 18);
    if !ok {
        font.draw_text(60, 108, "QR ENCODE FAILED", (255, 80, 80));
    }
    font.draw_text(4, 228, foot, (150, 170, 200));
    gpu::draw_sync();
    fb.swap();
}

fn hold(vblanks: u32) {
    let mut i = 0u32;
    while i < vblanks {
        interrupts::wait_vblank();
        i += 1;
    }
}

fn show_progress(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8, name: &str) {
    let mut l = Line::new();
    l.push("VXHT/");
    l.hex(run as u32, 4);
    l.push("/S/");
    l.dec(idx as u32);
    l.push("/");
    l.push(name);
    let mut h = Line::new();
    h.push("VXHT ");
    h.hex(run as u32, 4);
    h.push(" START ");
    h.dec(idx as u32);
    h.push(" ");
    h.push(name);
    present_page(fb, font, h.as_str(), "RECORDING QR...", l.as_str());
    hold(150);
}

fn show_result(
    fb: &mut screen::Screen,
    font: &FontAtlas,
    run: u16,
    idx: u8,
    name: &str,
    ok: bool,
    details: &str,
) {
    unsafe {
        let slot = &mut (*core::ptr::addr_of_mut!(DETAILS))[(idx - 1) as usize];
        slot.clear();
        slot.push(details);
    }
    let mut l = Line::new();
    l.push("VXHT/");
    l.hex(run as u32, 4);
    l.push("/R/");
    l.dec(idx as u32);
    l.push("/");
    l.push(name);
    l.push("/OK=");
    l.push(if ok { "1" } else { "0" });
    l.push("/");
    l.push(details);
    let mut h = Line::new();
    h.push("VXHT ");
    h.hex(run as u32, 4);
    h.push(" RESULT ");
    h.dec(idx as u32);
    h.push(" ");
    h.push(name);
    h.push(if ok { " OK" } else { " FAIL" });
    present_page(fb, font, h.as_str(), "HOLD FOR QR CAPTURE", l.as_str());
    hold(240);
}

fn err_code(e: psx_mc::Error) -> u8 {
    match e {
        psx_mc::Error::NoCard => 1,
        psx_mc::Error::Protocol => 2,
        psx_mc::Error::BadChecksum => 3,
        psx_mc::Error::OutOfRange => 4,
        psx_mc::Error::NotFormatted => 5,
        psx_mc::Error::NotFound => 6,
        psx_mc::Error::NoSpace => 7,
        psx_mc::Error::Exists => 8,
        psx_mc::Error::Corrupt => 9,
        psx_mc::Error::BufferTooSmall => 10,
        psx_mc::Error::BadContainer => 11,
        psx_mc::Error::Compression => 12,
        psx_mc::Error::BadName => 13,
    }
}

fn outcome_code(o: &Outcome) -> u8 {
    match o {
        Outcome::Saved => 1,
        Outcome::NeedFormat => 2,
        Outcome::CardChanged => 3,
        Outcome::NoCard => 4,
        Outcome::Full => 5,
        Outcome::WrongCard => 6,
        Outcome::Removed => 7,
        Outcome::Failed => 8,
        Outcome::DemoSaved => 9,
    }
}

fn card_free(c: &mut psx_mc::Card<psx_mc::HardwareCard>) -> Option<(usize, usize)> {
    let mut list = [psx_mc::Entry { name: [0; psx_mc::MAX_NAME_LEN + 1], name_len: 0, blocks: 0 }; psx_mc::DATA_BLOCKS];
    let n = c.list(&mut list).ok()?;
    let mut used = 0usize;
    let mut i = 0usize;
    while i < n {
        used += list[i].blocks as usize;
        i += 1;
    }
    Some((n, psx_mc::DATA_BLOCKS.saturating_sub(used)))
}

fn test_timer(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8) -> bool {
    show_progress(fb, font, run, idx, "TIMER");
    let t0 = interrupts::vblank_count();
    let mut i = 0u32;
    while i < 60 {
        interrupts::wait_vblank();
        i += 1;
    }
    let dt = interrupts::vblank_count().wrapping_sub(t0);
    let ok = (58..=62).contains(&dt);
    let mut d = Line::new();
    d.push("VBLANKS=");
    d.dec(dt);
    d.push("/REQ=60");
    show_result(fb, font, run, idx, "TIMER", ok, d.as_str());
    ok
}

fn test_disc(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8) -> bool {
    show_progress(fb, font, run, idx, "DISC");
    let game = music::disc_is_game();
    let count = music::cd_demo_count();
    let mut magic_ok = false;
    let mut rd_ticks = 0u32;
    if let Some((lba, size)) = music::cd_demo_extent(0) {
        let t0 = interrupts::vblank_count();
        let mut reader = psx_pack::cd::SectorReader::with_cd(unsafe { psx_io::periph::Cd::steal() });
        if reader.prepare() && reader.start_read(lba) {
            let mut sector = [0u32; psx_pack::cd::SECTOR_WORDS];
            if reader.read_sector(&mut sector) {
                let bytes = psx_io::iso::as_bytes(&sector);
                magic_ok = size >= 4 && &bytes[..4] == b"VXDM";
            }
            let _ = reader.stop_proved();
        }
        rd_ticks = interrupts::vblank_count().wrapping_sub(t0);
    }
    let ok = game && count >= 1 && magic_ok;
    let mut d = Line::new();
    d.push("GAME=");
    d.dec(game as u32);
    d.push("/COUNT=");
    d.dec(count as u32);
    d.push("/MAGIC=");
    d.dec(magic_ok as u32);
    d.push("/T=");
    d.dec(rd_ticks);
    show_result(fb, font, run, idx, "DISC", ok, d.as_str());
    ok
}

fn test_pad(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8) -> bool {
    show_progress(fb, font, run, idx, "PAD");
    unsafe { crate::LIVE_STICK_CENTER_VALID = false };
    let mut conn = 0u32;
    let mut analog = 0u32;
    let mut valid = 0u32;
    let mut unk = 0u32;
    let mut sum = [0u32; 4];
    let mut mn = [255u8; 4];
    let mut mx = [0u8; 4];
    let mut btn_or = 0u16;
    let n = 90u32;
    let mut i = 0u32;
    while i < n {
        interrupts::wait_vblank();
        let st = crate::read_pad();
        if st.is_connected() {
            conn += 1;
            if st.is_analog() { analog += 1; }
            let s = st.sticks;
            let vals = [s.left_x, s.left_y, s.right_x, s.right_y];
            let mut k = 0usize;
            while k < 4 {
                sum[k] += vals[k] as u32;
                if vals[k] < mn[k] { mn[k] = vals[k]; }
                if vals[k] > mx[k] { mx[k] = vals[k]; }
                k += 1;
            }
            let _ = crate::live_sticks(&st);
            valid += 1;
        } else if matches!(st.mode, psx_pad::PadMode::Unknown) {
            unk += 1;
        }
        btn_or |= st.buttons.bits();
        i += 1;
    }
    let c = unsafe { crate::LIVE_STICK_CENTER };
    let calok = unsafe { crate::LIVE_STICK_CENTER_VALID };
    let ok = conn >= n - 2 && valid >= n - 2 && unk == 0;
    let mut d = Line::new();
    d.push("MODE=");
    d.push(if analog > n / 2 { "ANALOG" } else if conn > 0 { "DIGITAL" } else { "NONE" });
    d.push("/CONN=");
    d.dec(conn);
    d.push("/VALID=");
    d.dec(valid);
    d.push("/UNK=");
    d.dec(unk);
    d.push("/BTN=");
    d.hex(btn_or as u32, 4);
    d.push("/AVG=");
    let mut k = 0usize;
    while k < 4 {
        if k != 0 { d.push(","); }
        d.dec((sum[k] + n / 2) / n);
        k += 1;
    }
    d.push("/RANGE=");
    k = 0;
    while k < 4 {
        if k != 0 { d.push(","); }
        d.dec((mx[k] as i32 - mn[k] as i32) as u32);
        k += 1;
    }
    d.push("/CAL=");
    d.push(if calok { "1" } else { "0" });
    d.push(":");
    k = 0;
    while k < 4 {
        if k != 0 { d.push(","); }
        d.dec(c[k] as u32);
        k += 1;
    }
    show_result(fb, font, run, idx, "PAD", ok, d.as_str());
    ok
}

fn test_card(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8) -> (bool, bool, usize) {
    show_progress(fb, font, run, idx, "CARD");
    let mut c = save::card();
    let mut d = Line::new();
    let mut ok = false;
    let mut card_ok = false;
    let mut free = 0usize;
    let fmt = match c.is_formatted() {
        Ok(v) => v,
        Err(e) => {
            d.push("ERR=");
            d.dec(err_code(e) as u32);
            show_result(fb, font, run, idx, "CARD", false, d.as_str());
            return (false, false, 0);
        }
    };
    d.push("FMT=");
    d.dec(fmt as u32);
    if fmt {
        if let Some((n, f)) = card_free(&mut c) {
            d.push("/FILES=");
            d.dec(n as u32);
            d.push("/FREE=");
            d.dec(f as u32);
            free = f;
            card_ok = true;
        } else {
            d.push("/LIST=0");
        }
        if card_ok && free >= 1 {
            const NAME: &str = "BESLES-00000VXTEST1";
            const TITLE: &str = "VOXIDE HWTEST";
            let _ = c.delete(NAME);
            let buf = save::card_buf();
            let mut i = 0usize;
            while i < 256 { buf[i] = (i as u8).wrapping_mul(73).wrapping_add(11); i += 1; }
            let t0 = interrupts::vblank_count();
            let wr = c.write(NAME, TITLE, &buf[..256]);
            let wt = interrupts::vblank_count().wrapping_sub(t0);
            let t1 = interrupts::vblank_count();
            let rd = c.read(NAME, buf);
            let rt = interrupts::vblank_count().wrapping_sub(t1);
            let mut match_ok = false;
            if let Ok(len) = rd {
                if len == 256 {
                    match_ok = true;
                    let mut j = 0usize;
                    while j < 256 {
                        let want = (j as u8).wrapping_mul(73).wrapping_add(11);
                        if buf[j] != want { match_ok = false; break; }
                        j += 1;
                    }
                }
            }
            let t2 = interrupts::vblank_count();
            let del = c.delete(NAME);
            let dt = interrupts::vblank_count().wrapping_sub(t2);
            let wr_ok = wr.is_ok();
            let rd_ok = rd.is_ok() && match_ok;
            let del_ok = del.is_ok();
            d.push("/WR=");
            d.push(if wr_ok { "1" } else { "0" });
            d.push("/RD=");
            d.push(if rd_ok { "1" } else { "0" });
            d.push("/DEL=");
            d.push(if del_ok { "1" } else { "0" });
            d.push("/WT=");
            d.dec(wt);
            d.push("/RT=");
            d.dec(rt);
            d.push("/DT=");
            d.dec(dt);
            if let Err(e) = wr { d.push("/WE="); d.dec(err_code(e) as u32); }
            ok = card_ok && wr_ok && rd_ok && del_ok;
        } else if card_ok {
            d.push("/NOSPACE=1");
        }
    }
    // Restore free count after our temporary file cleanup.
    if let Some((_, f2)) = card_free(&mut c) { free = f2; }
    d.push("/F2=");
    d.dec(free as u32);
    show_result(fb, font, run, idx, "CARD", ok, d.as_str());
    (ok, fmt && free > 0, free)
}

fn test_world(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8, have_card: bool, free: usize) -> bool {
    show_progress(fb, font, run, idx, "WORLD");
    let mut d = Line::new();
    if !have_card || free == 0 {
        d.push("SKIP=NOCARD");
        show_result(fb, font, run, idx, "WORLD", false, d.as_str());
        return false;
    }
    crate::reset_session();
    let player = crate::spawn_player();
    let t0 = interrupts::vblank_count();
    save::begin(&player, 0);
    let outcome = loop {
        if let Some(o) = save::pump() {
            break o;
        }
        interrupts::wait_vblank();
    };
    let ticks = interrupts::vblank_count().wrapping_sub(t0);
    let mut saved = false;
    let mut slot = 0xFFu8;
    if matches!(outcome, Outcome::Saved) {
        if let Some(s) = save::current_slot() {
            slot = s;
            saved = true;
        }
    }
    let mut listed = false;
    let mut deleted = false;
    if saved {
        let ws = save::worlds();
        let mut i = 0usize;
        while i < ws.count {
            if ws.entries[i].slot == slot { listed = true; }
            i += 1;
        }
        deleted = save::delete_world(slot);
    }
    crate::reset_session();
    let ok = saved && listed && deleted;
    d.push("SLOT=");
    d.dec(slot as u32);
    d.push("/TICKS=");
    d.dec(ticks);
    d.push("/OUT=");
    d.dec(outcome_code(&outcome) as u32);
    d.push("/LIST=");
    d.dec(listed as u32);
    d.push("/DEL=");
    d.dec(deleted as u32);
    show_result(fb, font, run, idx, "WORLD", ok, d.as_str());
    ok
}

fn test_demo(fb: &mut screen::Screen, font: &FontAtlas, run: u16, idx: u8, have_card: bool, free: usize) -> bool {
    show_progress(fb, font, run, idx, "DEMO");
    let mut d = Line::new();
    if !have_card || free == 0 {
        d.push("SKIP=NOCARD");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    }
    crate::reset_session();
    let mut player = crate::spawn_player();
    let snap_len = {
        let scratch = save::demo_snapshot_scratch();
        save::serialize_into(scratch, &mut player, 0)
    };
    if snap_len > save::demo_snapshot_scratch().len() || !save::payload_valid(&save::demo_snapshot_scratch()[..snap_len]) {
        d.push("ERR=SNAP");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    }
    let Some(minb) = crate::demo::min_blocks(snap_len) else {
        d.push("ERR=SIZE");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    };
    if minb > free {
        d.push("ERR=SPACE");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    }
    let blocks = minb.min(crate::demo::MAX_BLOCKS);
    if !crate::demo_run::begin_recording(&mut player, snap_len, blocks as u8, 0) {
        d.push("ERR=BEGIN");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    }
    let mut rec_ok = true;
    let mut fi = 0u32;
    while fi < 6 {
        let st = crate::demo::FrameState { buttons: 0, sticks: [0; 4], sim_n: 1 };
        if !crate::demo_run::record_frame(st) { rec_ok = false; break; }
        fi += 1;
    }
    if !rec_ok {
        crate::demo_run::cancel_recording();
        d.push("ERR=REC");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    }
    let Some(len) = crate::demo_run::assemble_recording() else {
        crate::demo_run::cancel_recording();
        d.push("ERR=ASM");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    };
    if !save::begin_demo_write(len) {
        d.push("ERR=WRITE");
        show_result(fb, font, run, idx, "DEMO", false, d.as_str());
        return false;
    }
    let t0 = interrupts::vblank_count();
    let outcome = loop {
        if let Some(o) = save::pump() {
            break o;
        }
        interrupts::wait_vblank();
    };
    let ticks = interrupts::vblank_count().wrapping_sub(t0);
    let mut saved = false;
    let mut slot = 0xFFu8;
    if matches!(outcome, Outcome::DemoSaved) {
        if let Some(s) = save::demo_saved_slot() {
            slot = s;
            saved = true;
        }
    }
    let mut listed = false;
    let mut deleted = false;
    if saved {
        let demos = save::demos();
        let mut i = 0usize;
        while i < demos.count {
            if demos.entries[i].slot == slot && demos.entries[i].valid { listed = true; }
            i += 1;
        }
        deleted = save::delete_demo(slot);
    }
    crate::reset_session();
    let ok = saved && listed && deleted;
    d.push("SLOT=");
    d.dec(slot as u32);
    d.push("/BLOCKS=");
    d.dec(blocks as u32);
    d.push("/BYTES=");
    d.dec(len as u32);
    d.push("/TICKS=");
    d.dec(ticks);
    d.push("/OUT=");
    d.dec(outcome_code(&outcome) as u32);
    d.push("/LIST=");
    d.dec(listed as u32);
    d.push("/DEL=");
    d.dec(deleted as u32);
    show_result(fb, font, run, idx, "DEMO", ok, d.as_str());
    ok
}

/// Run the hardware suite until power-off. `fb` and `font` are the booted
/// screen/font; the game world is never entered.
#[inline(never)]
#[optimize(size)]
pub fn run(fb: &mut screen::Screen, font: &FontAtlas) {
    crate::settle_gpu();
    let run_id = (interrupts::vblank_count() & 0xFFFF) as u16;
    // Give the operator a moment to make sure the controller and card are in.
    let mut start = Line::new();
    start.push("VXHT/");
    start.hex(run_id as u32, 4);
    start.push("/BOOT/INSERT CARD+CONTROLLER");
    present_page(fb, font, "VOXIDE HARDWARE TEST", "STARTING...", start.as_str());
    hold(120);

    let mut pass = 0u32;
    let mut fail = 0u32;
    let mut results: [bool; 6] = [false; 6];
    // 1 TIMER
    let ok = test_timer(fb, font, run_id, 1);
    results[0] = ok; if ok { pass += 1; } else { fail += 1; }
    // 2 DISC
    let ok = test_disc(fb, font, run_id, 2);
    results[1] = ok; if ok { pass += 1; } else { fail += 1; }
    // 3 PAD
    let ok = test_pad(fb, font, run_id, 3);
    results[2] = ok; if ok { pass += 1; } else { fail += 1; }
    // 4 CARD
    let (ok, have_card, free) = test_card(fb, font, run_id, 4);
    results[3] = ok; if ok { pass += 1; } else { fail += 1; }
    // 5 WORLD
    let ok = test_world(fb, font, run_id, 5, have_card, free);
    results[4] = ok; if ok { pass += 1; } else { fail += 1; }
    // 6 DEMO
    let ok = test_demo(fb, font, run_id, 6, have_card, free);
    results[5] = ok; if ok { pass += 1; } else { fail += 1; }

    let mut done = Line::new();
    done.push("VXHT/");
    done.hex(run_id as u32, 4);
    done.push("/DONE/PASS=");
    done.dec(pass);
    done.push("/FAIL=");
    done.dec(fail);
    present_page(fb, font, "VOXIDE HARDWARE TEST DONE", "CYCLING RESULTS", done.as_str());
    hold(240);
    // Keep the result pages cycling forever for the capture recording.
    loop {
        let names = ["TIMER", "DISC", "PAD", "CARD", "WORLD", "DEMO"];
        let mut i = 0usize;
        while i < 6 {
            let detail = unsafe {
                let slot = &(*core::ptr::addr_of!(DETAILS))[i];
                // Copy out because show_result rewrites DETAILS[i] from the
                // same bytes; passing the slice directly aliases the static.
                let mut tmp = Line::new();
                tmp.push(slot.as_str());
                tmp
            };
            show_result(fb, font, run_id, (i + 1) as u8, names[i], results[i], detail.as_str());
            i += 1;
        }
    }
}
