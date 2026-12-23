//! Demo file format and input codec, shared by the PS1 build, host tests and
//! the host-side demo builder. Plain data and no dependencies, so host tools
//! can include it as it is.
//!
//! A demo is a header, an event/RLE input stream, an optional table of
//! jukebox commands, and a standard VOXS world snapshot of the starting
//! state. All integers are little-endian.

/// Demo container header bytes.
pub const HEADER_LEN: usize = 40;
/// Magic at the start of every demo file.
pub const MAGIC: [u8; 4] = *b"VXDM";
/// Current demo format version.
pub const VERSION: u16 = 1;
/// Header flag: the 7-byte jukebox command table is non-empty.
pub const FLAG_AUDIO: u16 = 1;
/// Header flag: the demo starts with GOD MODE enabled.
pub const FLAG_CHEAT_GOD: u16 = 1 << 1;
/// Header flag: the demo starts with HIDE HUD enabled.
pub const FLAG_CHEAT_HUD: u16 = 1 << 2;
/// Header flag: the demo starts with the player flying.
pub const FLAG_CHEAT_FLY: u16 = 1 << 3;
/// Header flag: the input stream includes modal UI frames (`sim_n = 0`, e.g.
/// sign read/edit keyboards) that are consumed inside those modals.
pub const FLAG_MODAL_FRAMES: u16 = 1 << 4;
/// All cheat state bits in the header.
pub const FLAG_CHEAT_MASK: u16 = FLAG_CHEAT_GOD | FLAG_CHEAT_HUD | FLAG_CHEAT_FLY;
/// All known header flags.
pub const FLAGS_KNOWN: u16 = FLAG_AUDIO | FLAG_CHEAT_MASK | FLAG_MODAL_FRAMES;
/// Fixed reserve for the jukebox command table.
pub const AUDIO_CAP: usize = 256;
/// One jukebox command record.
pub const AUDIO_REC: usize = 7;
/// Largest single-file budget the PS1 build offers.
pub const MAX_BLOCKS: usize = 4;
/// Minimal input budget reserved while choosing a block allocation.
pub const MIN_INPUT: usize = 64;
/// World display-name bytes in the header.
pub const NAME_BYTES: usize = 8;
/// Demo slots: 01..99.
pub const MAX_SLOTS: usize = 99;
/// Visited-chunk hash bitset (1024 bits).
pub const VISITED_BYTES: usize = 256;
/// Bits in the visited-chunk bitset.
pub const VISITED_BITS: usize = VISITED_BYTES * 8;
/// PS1 memory-card container header allowance (psx-mc CONTAINER_LEN).
pub const CONTAINER_LEN: usize = 16;
/// Payload capacity of the first card block (62 frames; title + icon use 2).
const FIRST_BLOCK_CAP: usize = (64 - 2) * 128;
/// Payload capacity of each continuation block.
const BLOCK_CAP: usize = 64 * 128;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub flags: u16,
    pub frame_count: u32,
    pub sim_ticks: u32,
    pub input_len: u16,
    pub audio_len: u16,
    pub snapshot_len: u32,
    pub checksum: u32,
    pub world_name: [u8; NAME_BYTES],
    pub slot: u8,
}

impl Header {
    pub const EMPTY: Header = Header {
        flags: 0,
        frame_count: 0,
        sim_ticks: 0,
        input_len: 0,
        audio_len: 0,
        snapshot_len: 0,
        checksum: 0,
        world_name: [b' '; NAME_BYTES],
        slot: 0,
    };

    /// Total file length described by the header.
    #[inline(always)]
    pub fn file_len(&self) -> Option<usize> {
        let body = (self.input_len as usize)
            .checked_add(self.audio_len as usize)?
            .checked_add(self.snapshot_len as usize)?;
        HEADER_LEN.checked_add(body)
    }
}

#[inline(always)]
fn get_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

#[inline(always)]
fn get_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[inline(always)]
fn put_u16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline(always)]
fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// FNV-1a over the 40-byte header with the checksum field treated as zero,
/// then the body bytes.
#[inline(never)]
#[optimize(size)]
pub fn checksum(header: &[u8], body: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    let mut i = 0;
    while i < HEADER_LEN {
        let b = if (24..28).contains(&i) {
            0
        } else {
            header.get(i).copied().unwrap_or(0)
        };
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
        i += 1;
    }
    let mut j = 0;
    while j < body.len() {
        h ^= body[j] as u32;
        h = h.wrapping_mul(0x0100_0193);
        j += 1;
    }
    h
}

/// Parse and range-check a 40-byte header, without verifying the checksum or
/// the body. `buf` must include at least the header.
#[inline(never)]
#[optimize(size)]
pub fn parse_header(buf: &[u8]) -> Option<Header> {
    if buf.len() < HEADER_LEN || buf[..4] != MAGIC {
        return None;
    }
    if get_u16(buf, 4) != VERSION {
        return None;
    }
    let flags = get_u16(buf, 6);
    if flags & !FLAGS_KNOWN != 0 {
        return None;
    }
    let frame_count = get_u32(buf, 8);
    let sim_ticks = get_u32(buf, 12);
    let input_len = get_u16(buf, 16);
    let audio_len = get_u16(buf, 18);
    let snapshot_len = get_u32(buf, 20);
    let checksum = get_u32(buf, 24);
    let mut world_name = [0u8; NAME_BYTES];
    world_name.copy_from_slice(&buf[28..36]);
    let slot = buf[36];
    if slot as usize >= MAX_SLOTS || buf[37] != 0 || buf[38] != 0 || buf[39] != 0 {
        return None;
    }
    if audio_len as usize > AUDIO_CAP || audio_len as usize % AUDIO_REC != 0 {
        return None;
    }
    if flags & FLAG_AUDIO == 0 && audio_len != 0 {
        return None;
    }
    if flags & FLAG_AUDIO != 0 && audio_len == 0 {
        return None;
    }
    if snapshot_len == 0 {
        return None;
    }
    let h = Header {
        flags,
        frame_count,
        sim_ticks,
        input_len,
        audio_len,
        snapshot_len,
        checksum,
        world_name,
        slot,
    };
    let total = h.file_len()?;
    if total > buf.len() {
        return None;
    }
    Some(h)
}

/// Serialize a header into 40 bytes. The checksum field is written as given
/// (use zero before sealing).
#[inline(always)]
pub fn write_header(out: &mut [u8; HEADER_LEN], h: &Header) {
    out[..4].copy_from_slice(&MAGIC);
    put_u16(out, 4, VERSION);
    put_u16(out, 6, h.flags);
    put_u32(out, 8, h.frame_count);
    put_u32(out, 12, h.sim_ticks);
    put_u16(out, 16, h.input_len);
    put_u16(out, 18, h.audio_len);
    put_u32(out, 20, h.snapshot_len);
    put_u32(out, 24, h.checksum);
    out[28..36].copy_from_slice(&h.world_name);
    out[36] = h.slot;
    out[37] = 0;
    out[38] = 0;
    out[39] = 0;
}

/// Fill in the header's checksum over `buf[..len]` (header + body). The
/// header fields must already be in `buf[0..40]`; the checksum itself is
/// zeroed for the hash and then written.
#[inline(never)]
#[optimize(size)]
pub fn seal(buf: &mut [u8], len: usize) -> bool {
    if len < HEADER_LEN || len > buf.len() || parse_header(&buf[..len]).is_none() {
        return false;
    }
    put_u32(buf, 24, 0);
    let cs = checksum(&buf[..HEADER_LEN], &buf[HEADER_LEN..len]);
    put_u32(buf, 24, cs);
    true
}

/// Patch the demo slot byte (and reserved bytes) and recompute the checksum.
/// The header and body must already describe `buf.len()` bytes.
#[inline(never)]
#[optimize(size)]
pub fn patch_slot(buf: &mut [u8], slot: u8) -> bool {
    if slot as usize >= MAX_SLOTS || parse_header(buf).is_none() {
        return false;
    }
    let len = buf.len();
    buf[36] = slot;
    buf[37] = 0;
    buf[38] = 0;
    buf[39] = 0;
    seal(buf, len)
}

/// Validate a complete demo file: header, exact length, checksum, input
/// stream, audio table and snapshot length. Does not parse the VOXS snapshot
/// itself (the save loader does that).
#[inline(never)]
#[optimize(size)]
pub fn parse_file(buf: &[u8]) -> Option<Header> {
    let h = parse_header(buf)?;
    let total = h.file_len()?;
    if total != buf.len() {
        return None;
    }
    let body = &buf[HEADER_LEN..];
    let input_end = h.input_len as usize;
    let audio_end = input_end + h.audio_len as usize;
    let input = &body[..input_end];
    let audio = &body[input_end..audio_end];
    if !validate_stream(input, h.frame_count, h.sim_ticks) {
        return None;
    }
    if !validate_audio(audio, h.frame_count) {
        return None;
    }
    if checksum(&buf[..HEADER_LEN], body) != h.checksum {
        return None;
    }
    Some(h)
}

// ---- Input stream codec ----------------------------------------------------

/// One recorded gameplay frame. Sticks are raw pad bytes centred at 0x80,
/// quantised to 64 levels with `& 0xFC`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FrameState {
    pub buttons: u16,
    /// Left X/Y, right X/Y raw pad bytes (quantised, centred at 0x80).
    pub sticks: [u8; 4],
    pub sim_n: u8,
}

impl FrameState {
    pub const NEUTRAL: FrameState = FrameState {
        buttons: 0,
        sticks: [0x80; 4],
        sim_n: 1,
    };

    /// Quantise the four raw stick bytes and keep the buttons and sim tick
    /// count.
    pub const fn from_raw(
        buttons: u16,
        left_x: u8,
        left_y: u8,
        right_x: u8,
        right_y: u8,
        sim_n: u32,
    ) -> FrameState {
        FrameState {
            buttons,
            sticks: [left_x & 0xFC, left_y & 0xFC, right_x & 0xFC, right_y & 0xFC],
            sim_n: if sim_n > u8::MAX as u32 {
                u8::MAX
            } else {
                sim_n as u8
            },
        }
    }
}

const MASK_BUTTONS: u8 = 1 << 0;
const MASK_SIM: u8 = 1 << 5;

/// Encode the event-RLE input stream incrementally. Unchanged frames only
/// bump a skip counter; a changed frame emits a LEB128 skip, a changed-field
/// mask and the new field values.
pub struct Encoder {
    pub prev: FrameState,
    pub skip: u32,
    pub len: usize,
}

impl Encoder {
    pub const fn new() -> Self {
        Encoder {
            prev: FrameState::NEUTRAL,
            skip: 0,
            len: 0,
        }
    }

    /// Append one frame to `out`. Returns false, changing nothing, if the
    /// changed event would not fit before `out.len()`.
    #[inline(never)]
    #[optimize(size)]
    pub fn push(&mut self, out: &mut [u8], state: FrameState) -> bool {
        if state == self.prev {
            self.skip = self.skip.saturating_add(1);
            return true;
        }
        let p = self.prev;
        let mut mask = 0u8;
        let mut vals = [0u8; 6];
        if state.buttons != p.buttons {
            mask |= MASK_BUTTONS;
            let x = state.buttons ^ p.buttons;
            vals[0] = x as u8;
            vals[1] = (x >> 8) as u8;
        }
        let mut i = 0;
        while i < 4 {
            if state.sticks[i] != p.sticks[i] {
                mask |= 1 << (i + 1);
                vals[i + 2] = state.sticks[i];
            }
            i += 1;
        }
        if state.sim_n != p.sim_n {
            mask |= MASK_SIM;
        }
        let fields = (if mask & MASK_BUTTONS != 0 { 2 } else { 0 })
            + (mask & !MASK_BUTTONS).count_ones() as usize;
        let mut skip_bytes = 1;
        let mut v = self.skip;
        while v >= 0x80 {
            v >>= 7;
            skip_bytes += 1;
        }
        let Some(end) = self.len.checked_add(skip_bytes + 1 + fields) else {
            return false;
        };
        if end > out.len() {
            return false;
        }
        let mut at = self.len;
        let mut v = self.skip;
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out[at] = b;
            at += 1;
            if v == 0 {
                break;
            }
        }
        out[at] = mask;
        at += 1;
        if mask & MASK_BUTTONS != 0 {
            out[at] = vals[0];
            out[at + 1] = vals[1];
            at += 2;
        }
        let mut i = 1;
        while i < 5 {
            if mask & (1 << i) != 0 {
                out[at] = vals[i + 1];
                at += 1;
            }
            i += 1;
        }
        if mask & MASK_SIM != 0 {
            out[at] = state.sim_n;
        }
        self.prev = state;
        self.skip = 0;
        self.len = end;
        true
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DecodeStep {
    Frame(FrameState),
    End,
    Error,
}

/// Decode a stream frame by frame. The tail of the stream holds the last
/// state until `frame_count` frames have been produced.
#[derive(Copy, Clone)]
pub struct Decoder {
    pub at: usize,
    pub prev: FrameState,
    pub skip: u32,
    pub pending: Option<FrameState>,
    pub frames_done: u32,
    pub ticks_done: u32,
    pub frame_count: u32,
    pub sim_ticks_total: u32,
    pub failed: bool,
}

impl Decoder {
    pub const fn new(frame_count: u32, sim_ticks_total: u32) -> Self {
        Decoder {
            at: 0,
            prev: FrameState::NEUTRAL,
            skip: 0,
            pending: None,
            frames_done: 0,
            ticks_done: 0,
            frame_count,
            sim_ticks_total,
            failed: false,
        }
    }

    #[inline(never)]
    #[optimize(size)]
    fn read_uleb(input: &[u8], at: &mut usize) -> Option<u32> {
        let mut v: u32 = 0;
        let mut shift = 0u32;
        let mut n = 0usize;
        loop {
            let b = *input.get(*at)?;
            *at += 1;
            n += 1;
            if n > 5 {
                return None;
            }
            let low = (b & 0x7f) as u32;
            if shift == 28 && low > 0x0f {
                return None;
            }
            v |= low << shift;
            if b & 0x80 == 0 {
                if n > 1 && b == 0 {
                    return None; // non-canonical trailing zero group
                }
                return Some(v);
            }
            shift += 7;
        }
    }

    #[inline(never)]
    #[optimize(size)]
    fn fail(&mut self) -> DecodeStep {
        self.failed = true;
        DecodeStep::Error
    }

    #[inline(never)]
    #[optimize(size)]
    fn emit(&mut self, st: FrameState) -> DecodeStep {
        self.frames_done += 1;
        self.ticks_done = self.ticks_done.wrapping_add(st.sim_n as u32);
        DecodeStep::Frame(st)
    }

    /// Decode the next frame from `input`. Once `frame_count` frames have
    /// been returned this returns End; malformed/overlong streams return
    /// Error and latch `failed`.
    #[optimize(size)]
    pub fn next_frame(&mut self, input: &[u8]) -> DecodeStep {
        if self.failed {
            return DecodeStep::Error;
        }
        if self.frames_done >= self.frame_count {
            return DecodeStep::End;
        }
        if self.pending.is_none() {
            if self.at >= input.len() {
                let st = self.prev;
                return self.emit(st);
            }
            let mut at = self.at;
            let Some(skip) = Self::read_uleb(input, &mut at) else {
                return self.fail();
            };
            let Some(&mask) = input.get(at) else {
                return self.fail();
            };
            at += 1;
            if mask & 0xC0 != 0 || skip >= self.frame_count - self.frames_done {
                return self.fail();
            }
            let mut st = self.prev;
            if mask & MASK_BUTTONS != 0 {
                if at + 2 > input.len() {
                    return self.fail();
                }
                st.buttons = self.prev.buttons ^ get_u16(input, at);
                at += 2;
            }
            let mut i = 0;
            while i < 4 {
                if mask & (1 << (i + 1)) != 0 {
                    let Some(&b) = input.get(at) else {
                        return self.fail();
                    };
                    st.sticks[i] = b;
                    at += 1;
                }
                i += 1;
            }
            if mask & MASK_SIM != 0 {
                let Some(&b) = input.get(at) else {
                    return self.fail();
                };
                st.sim_n = b;
                at += 1;
            }
            self.at = at;
            self.pending = Some(st);
            self.skip = skip;
        }
        if self.skip > 0 {
            self.skip -= 1;
            let st = self.prev;
            return self.emit(st);
        }
        let Some(st) = self.pending.take() else {
            return self.fail();
        };
        self.prev = st;
        self.emit(st)
    }
}

/// Fully validate an encoded input stream against the header counts.
#[inline(always)]
pub fn validate_stream(input: &[u8], frame_count: u32, sim_ticks: u32) -> bool {
    let mut d = Decoder::new(frame_count, sim_ticks);
    let mut n = 0u32;
    loop {
        match d.next_frame(input) {
            DecodeStep::Frame(_) => {
                n += 1;
                if n > frame_count {
                    return false;
                }
            }
            DecodeStep::End => break,
            DecodeStep::Error => return false,
        }
    }
    d.frames_done == frame_count
        && d.ticks_done == sim_ticks
        && d.at == input.len()
        && d.pending.is_none()
        && d.skip == 0
}

// ---- Jukebox command side-table --------------------------------------------

pub const AUDIO_STOP: u8 = 0;
pub const AUDIO_PLAY: u8 = 1;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AudioEvent {
    pub frame: u32,
    pub cmd: u8,
    pub a: u8,
    pub b: u8,
}

/// Serialize one 7-byte command record into `out[..7]`.
#[optimize(size)]
pub fn encode_audio(e: &AudioEvent, out: &mut [u8]) -> bool {
    if e.cmd > AUDIO_PLAY || out.len() < AUDIO_REC {
        return false;
    }
    put_u32(out, 0, e.frame);
    out[4] = e.cmd;
    out[5] = e.a;
    out[6] = e.b;
    true
}

/// Decode one 7-byte command record from `src[..7]`.
#[optimize(size)]
pub fn decode_audio(src: &[u8]) -> Option<AudioEvent> {
    if src.len() < AUDIO_REC {
        return None;
    }
    let cmd = src[4];
    if cmd > AUDIO_PLAY {
        return None;
    }
    if cmd == AUDIO_PLAY && src[6] > 2 {
        return None;
    }
    Some(AudioEvent {
        frame: get_u32(src, 0),
        cmd,
        a: src[5],
        b: src[6],
    })
}

/// Validate the audio table: whole records, known commands, modes and frame
/// indices before the end of the demo.
#[inline(always)]
pub fn validate_audio(audio: &[u8], frame_count: u32) -> bool {
    if audio.len() % AUDIO_REC != 0 || audio.len() > AUDIO_CAP {
        return false;
    }
    let mut at = 0;
    while at < audio.len() {
        let Some(e) = decode_audio(&audio[at..]) else {
            return false;
        };
        if e.frame >= frame_count {
            return false;
        }
        at += AUDIO_REC;
    }
    true
}

// ---- Memory-card block budget ----------------------------------------------

/// Card blocks needed for a stored payload of `stored` bytes (container
/// header included), matching psx-mc's exact rule.
pub const fn blocks_for_total(total: usize) -> usize {
    if total <= FIRST_BLOCK_CAP {
        1
    } else {
        1 + ((total - FIRST_BLOCK_CAP) + BLOCK_CAP - 1) / BLOCK_CAP
    }
}

/// Card blocks needed for a demo file of `stored` payload bytes (the 16-byte
/// card container header is added here).
pub const fn blocks_for_len(stored: usize) -> usize {
    blocks_for_total(CONTAINER_LEN + stored)
}

/// Largest demo file length that fits `blocks` card blocks.
pub const fn payload_capacity(blocks: usize) -> usize {
    if blocks == 0 {
        0
    } else {
        let total = if blocks == 1 {
            FIRST_BLOCK_CAP
        } else {
            FIRST_BLOCK_CAP + (blocks - 1) * BLOCK_CAP
        };
        total - CONTAINER_LEN
    }
}

/// Smallest block allocation that holds the full snapshot, the audio reserve
/// and the minimal input budget, or None when even MAX_BLOCKS cannot.
#[inline(never)]
#[optimize(size)]
pub fn min_blocks(snapshot_len: usize) -> Option<usize> {
    let need = HEADER_LEN
        .checked_add(snapshot_len)?
        .checked_add(AUDIO_CAP)?
        .checked_add(MIN_INPUT)?;
    let mut b = 1usize;
    while b <= MAX_BLOCKS {
        if payload_capacity(b) >= need {
            return Some(b);
        }
        b += 1;
    }
    None
}

/// Input bytes available once header, full snapshot reservation and the
/// audio reserve are accounted for in a `blocks`-block file.
#[inline(never)]
#[optimize(size)]
pub fn input_cap(blocks: usize, snapshot_len: usize) -> Option<usize> {
    payload_capacity(blocks)
        .checked_sub(HEADER_LEN)?
        .checked_sub(AUDIO_CAP)?
        .checked_sub(snapshot_len)
}

// ---- Visited-chunk hash bitset ---------------------------------------------

#[inline]
fn chunk_hash(dim: u8, cx: i32, cz: i32) -> usize {
    let mut h = (cx as u32)
        .wrapping_mul(0x9E37_79B1)
        ^ (cz as u32).wrapping_mul(0x85EB_CA77)
        ^ ((dim as u32) << 24);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    (h as usize) & (VISITED_BITS - 1)
}

/// Mark one chunk visited. Collisions only retain extra edit records.
#[optimize(size)]
pub fn mark_visited(bits: &mut [u8; VISITED_BYTES], dim: u8, cx: i32, cz: i32) {
    let i = chunk_hash(dim, cx, cz);
    bits[i >> 3] |= 1u8 << (i & 7);
}

/// Whether a chunk may have been visited (hash collisions can return true).
#[optimize(size)]
pub fn is_visited(bits: &[u8; VISITED_BYTES], dim: u8, cx: i32, cz: i32) -> bool {
    let i = chunk_hash(dim, cx, cz);
    bits[i >> 3] & (1u8 << (i & 7)) != 0
}

/// Mark the 5x5 ring of chunks around the player's chunk.
#[inline(never)]
#[optimize(size)]
pub fn mark_ring(bits: &mut [u8; VISITED_BYTES], dim: u8, pcx: i32, pcz: i32) {
    let mut dz = -2;
    while dz <= 2 {
        let mut dx = -2;
        while dx <= 2 {
            mark_visited(bits, dim, pcx + dx, pcz + dz);
            dx += 1;
        }
        dz += 1;
    }
}
