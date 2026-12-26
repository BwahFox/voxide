//! Demo file format and input codec, shared by the PS1 build, host tests and
//! the host-side demo builder. Plain data and no dependencies, so host tools
//! can include it as it is.
//!
//! A demo is a header, an event/RLE input stream, an optional table of
//! jukebox commands, and a standard VOXS world snapshot of the starting
//! state. All integers are little-endian.

/// Demo container header bytes.
pub const HEADER_LEN: usize = 44;
/// Magic at the start of every demo file.
pub const MAGIC: [u8; 4] = *b"VXDM";
/// Current demo format version.
pub const VERSION: u16 = 2;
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
/// Highest frozen UI-layout revision a demo header can name (`LAYOUT0.DAT`..).
pub const MAX_LAYOUT_ID: u8 = 100;
/// Profile flag: vertical look is inverted.
pub const PROFILE_INVERT_Y: u8 = 1 << 0;
/// Profile flag: L3 toggles sprint.
pub const PROFILE_SPRINT_TOGGLE: u8 = 1 << 1;
/// Profile flag: Circle toggles sneak.
pub const PROFILE_SNEAK_TOGGLE: u8 = 1 << 2;
/// Profile flag: walk view bobbing is enabled.
pub const PROFILE_BOBBING: u8 = 1 << 3;
/// Profile flag: the four stick bytes are already deadzone-scaled signed axes
/// (`left_x, left_y, right_x, right_y` as i8), not semantic dir/speed pairs.
/// Used by `demo-convert` for legacy v1 recordings so their exact integer
/// stick vectors replay with no semantic rounding drift.
pub const PROFILE_RAW_AXES: u8 = 1 << 4;
/// All profile flag bits this format knows.
pub const PROFILE_FLAGS_KNOWN: u8 = PROFILE_INVERT_Y
    | PROFILE_SPRINT_TOGGLE
    | PROFILE_SNEAK_TOGGLE
    | PROFILE_BOBBING
    | PROFILE_RAW_AXES;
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
    /// Event-stream bytes.
    pub input_len: u16,
    /// Sim-tick RLE bytes.
    pub sim_len: u16,
    pub audio_len: u16,
    pub snapshot_len: u32,
    pub checksum: u32,
    pub world_name: [u8; NAME_BYTES],
    pub slot: u8,
    /// Look speed X, percent.
    pub look_speed_x: u8,
    /// Look speed Y, percent.
    pub look_speed_y: u8,
    /// `PROFILE_*` flags captured at recording start.
    pub profile_flags: u8,
    /// Frozen UI-layout revision (`LAYOUT<n>.DAT`).
    pub layout: u8,
}

impl Header {
    pub const EMPTY: Header = Header {
        flags: 0,
        frame_count: 0,
        sim_ticks: 0,
        input_len: 0,
        sim_len: 0,
        audio_len: 0,
        snapshot_len: 0,
        checksum: 0,
        world_name: [b' '; NAME_BYTES],
        slot: 0,
        look_speed_x: 100,
        look_speed_y: 100,
        profile_flags: 0,
        layout: 0,
    };

    /// Total file length described by the header.
    #[inline(always)]
    pub fn file_len(&self) -> Option<usize> {
        let body = (self.input_len as usize)
            .checked_add(self.sim_len as usize)?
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

/// FNV-1a over the header with the checksum field treated as zero, then the
/// body bytes.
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

/// Parse and range-check a header, without verifying the checksum or the
/// body. `buf` must include at least the header.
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
    let look_speed_x = buf[37];
    let look_speed_y = buf[38];
    let profile_flags = buf[39];
    let layout = buf[42];
    let sim_len = get_u16(buf, 40);
    if slot as usize >= MAX_SLOTS
        || layout >= MAX_LAYOUT_ID
        || buf[43] != 0
        || !(25..=200).contains(&look_speed_x)
        || !(25..=200).contains(&look_speed_y)
        || profile_flags & !PROFILE_FLAGS_KNOWN != 0
    {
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
        sim_len,
        audio_len,
        snapshot_len,
        checksum,
        world_name,
        slot,
        look_speed_x,
        look_speed_y,
        profile_flags,
        layout,
    };
    let total = h.file_len()?;
    if total > buf.len() {
        return None;
    }
    Some(h)
}

/// Serialize a header into `HEADER_LEN` bytes. The checksum field is written
/// as given (use zero before sealing).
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
    out[37] = h.look_speed_x;
    out[38] = h.look_speed_y;
    out[39] = h.profile_flags;
    put_u16(out, 40, h.sim_len);
    out[42] = h.layout;
    out[43] = 0;
}

/// Fill in the header's checksum over `buf[..len]` (header + body). The
/// header fields must already be in `buf[..HEADER_LEN]`; the checksum itself
/// is zeroed for the hash and then written.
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

/// Patch the demo slot byte and recompute the checksum. The header and body
/// must already describe `buf.len()` bytes.
#[inline(never)]
#[optimize(size)]
pub fn patch_slot(buf: &mut [u8], slot: u8) -> bool {
    if slot as usize >= MAX_SLOTS || parse_header(buf).is_none() {
        return false;
    }
    let len = buf.len();
    buf[36] = slot;
    seal(buf, len)
}

/// Validate a complete demo file: header, exact length, checksum, event and
/// sim-tick streams, audio table and snapshot length. Does not parse the VOXS
/// snapshot itself (the save loader does that).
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
    let sim_end = input_end + h.sim_len as usize;
    let audio_end = sim_end + h.audio_len as usize;
    let events = &body[..input_end];
    let sim = &body[input_end..sim_end];
    let audio = &body[sim_end..audio_end];
    if !validate_stream_mode(
        events,
        sim,
        h.frame_count,
        h.sim_ticks,
        h.profile_flags & PROFILE_RAW_AXES != 0,
    ) {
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

/// One recorded gameplay frame. `sticks` is `[left_dir, left_speed,
/// right_dir, right_speed]` in the semantic stick encoding below; `sim_n` is
/// carried by the separate sim-tick RLE stream.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FrameState {
    pub buttons: u16,
    pub sticks: [u8; 4],
    pub sim_n: u8,
}

impl FrameState {
    pub const NEUTRAL: FrameState = FrameState {
        buttons: 0,
        sticks: [0; 4],
        sim_n: 1,
    };

    /// Buttons only, sticks centred, and the given tick count (0 for modal
    /// UI frames).
    pub const fn with_buttons(buttons: u16, sim_n: u8) -> FrameState {
        FrameState {
            buttons,
            sticks: [0; 4],
            sim_n,
        }
    }

    /// Build a frame from already-encoded semantic sticks.
    pub fn from_semantic(
        buttons: u16,
        left: (u8, u8),
        right: (u8, u8),
        sim_n: u32,
    ) -> FrameState {
        FrameState {
            buttons,
            sticks: [left.0, left.1, right.0, right.1],
            sim_n: if sim_n > u8::MAX as u32 {
                u8::MAX
            } else {
                sim_n as u8
            },
        }
    }

    /// Map raw centred stick counts through the player's deadzones and the
    /// semantic direction/speed quantiser. Recording feeds the decoded result
    /// to gameplay and playback feeds the same decoded result, so the two
    /// passes cannot disagree.
    pub fn from_raw_sticks(
        buttons: u16,
        left_x: i16,
        left_y: i16,
        right_x: i16,
        right_y: i16,
        move_dz: i16,
        look_dz: i16,
        sim_n: u32,
    ) -> FrameState {
        Self::from_raw_sticks_outer(
            buttons, left_x, left_y, right_x, right_y, move_dz, 127, look_dz, sim_n,
        )
    }

    /// As [`from_raw_sticks`](Self::from_raw_sticks), with a separate outer
    /// saturation radius for the movement stick (live gameplay maps a full
    /// throw to full speed at the calibrated outer radius so a joystick's top
    /// speed matches the D-pad).
    pub fn from_raw_sticks_outer(
        buttons: u16,
        left_x: i16,
        left_y: i16,
        right_x: i16,
        right_y: i16,
        move_dz: i16,
        move_outer: i16,
        look_dz: i16,
        sim_n: u32,
    ) -> FrameState {
        let l = scale_stick_outer(left_x, left_y, move_dz, move_outer);
        let r = scale_stick(right_x, right_y, look_dz);
        let (ld, ls) = encode_stick(l.0, l.1);
        let (rd, rs) = encode_stick(r.0, r.1);
        FrameState::from_semantic(buttons, (ld, ls), (rd, rs), sim_n)
    }

    /// The deadzone-scaled stick vector this frame replays.
    pub fn stick_vectors(&self) -> ((i16, i16), (i16, i16)) {
        (
            decode_stick(self.sticks[0], self.sticks[1]),
            decode_stick(self.sticks[2], self.sticks[3]),
        )
    }

    /// Build a frame for `PROFILE_RAW_AXES`: the four bytes are already
    /// deadzone-scaled signed axes, clamped to -127..=127.
    pub fn from_scaled_axes(
        buttons: u16,
        left_x: i16,
        left_y: i16,
        right_x: i16,
        right_y: i16,
        sim_n: u32,
    ) -> FrameState {
        let b = |v: i16| if v < -127 { -127i8 } else if v > 127 { 127i8 } else { v as i8 };
        FrameState {
            buttons,
            sticks: [b(left_x) as u8, b(left_y) as u8, b(right_x) as u8, b(right_y) as u8],
            sim_n: if sim_n > u8::MAX as u32 { u8::MAX } else { sim_n as u8 },
        }
    }

    /// Exact signed axes for a `PROFILE_RAW_AXES` frame.
    pub fn raw_axis_vectors(&self) -> ((i16, i16), (i16, i16)) {
        (
            (self.sticks[0] as i8 as i16, self.sticks[1] as i8 as i16),
            (self.sticks[2] as i8 as i16, self.sticks[3] as i8 as i16),
        )
    }
}

/// Exact integer floor square root for small non-negative values.
#[inline]
fn isqrt_u32(mut value: u32) -> u32 {
    if value == 0 {
        return 0;
    }
    let mut root: u32 = 0;
    let mut bit: u32 = 1 << 30;
    while bit > value {
        bit >>= 2;
    }
    while bit != 0 {
        if value >= root + bit {
            value -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}

/// Radial deadzone with the game's scaled response (mirrors psx-pad's
/// `Deadzone::new(deadzone).scaled`). Inputs and outputs are centred counts.
#[inline]
pub fn scale_stick(x: i16, y: i16, deadzone: i16) -> (i16, i16) {
    scale_stick_outer(x, y, deadzone, 127)
}

/// [`scale_stick`] with the outer full-scale radius `outer` (mirrors
/// `Deadzone::new(deadzone).with_outer(outer).scaled`), so a shorter stick
/// throw or an off-centre calibration still reaches 127 at a full push.
#[inline]
pub fn scale_stick_outer(x: i16, y: i16, deadzone: i16, outer: i16) -> (i16, i16) {
    let inner = if deadzone < 0 { 0 } else { deadzone as i32 };
    let (fx, fy) = (x as i32, y as i32);
    let magnitude = isqrt_u32((fx * fx + fy * fy) as u32) as i32;
    if magnitude <= inner {
        return (0, 0);
    }
    let span = (outer as i32 - inner).max(1);
    let scaled = (((magnitude - inner) * 127) / span).min(127);
    (
        ((fx * scaled) / magnitude) as i16,
        ((fy * scaled) / magnitude) as i16,
    )
}

/// First-octant angle table: atan(i / 128) in 1/256-turn units (0..32).
const OCT: [u8; 129] = [
    0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 5,
    5, 5, 6, 6, 6, 7, 7, 7, 8, 8, 8, 8, 9, 9, 9, 10,
    10, 10, 11, 11, 11, 11, 12, 12, 12, 13, 13, 13, 13, 14, 14, 14,
    15, 15, 15, 15, 16, 16, 16, 17, 17, 17, 17, 18, 18, 18, 18, 19,
    19, 19, 19, 20, 20, 20, 20, 21, 21, 21, 21, 22, 22, 22, 22, 23,
    23, 23, 23, 23, 24, 24, 24, 24, 25, 25, 25, 25, 25, 26, 26, 26,
    26, 26, 27, 27, 27, 27, 27, 28, 28, 28, 28, 28, 29, 29, 29, 29,
    29, 29, 30, 30, 30, 30, 30, 31, 31, 31, 31, 31, 31, 32, 32, 32,
    32,
];

/// Unit directions in 1/256 turns, normalised so the larger axis is 127.
const DIRS: [(i8, i8); 256] = [
    (127, 0), (127, 3), (127, 6), (127, 9), (127, 13), (127, 16), (127, 19), (127, 22),
    (127, 25), (127, 29), (127, 32), (127, 35), (127, 39), (127, 42), (127, 45), (127, 49),
    (127, 53), (127, 56), (127, 60), (127, 64), (127, 68), (127, 72), (127, 76), (127, 80),
    (127, 85), (127, 89), (127, 94), (127, 99), (127, 104), (127, 110), (127, 115), (127, 121),
    (127, 127), (121, 127), (115, 127), (110, 127), (104, 127), (99, 127), (94, 127), (89, 127),
    (85, 127), (80, 127), (76, 127), (72, 127), (68, 127), (64, 127), (60, 127), (56, 127),
    (53, 127), (49, 127), (45, 127), (42, 127), (39, 127), (35, 127), (32, 127), (29, 127),
    (25, 127), (22, 127), (19, 127), (16, 127), (13, 127), (9, 127), (6, 127), (3, 127),
    (0, 127), (-3, 127), (-6, 127), (-9, 127), (-13, 127), (-16, 127), (-19, 127), (-22, 127),
    (-25, 127), (-29, 127), (-32, 127), (-35, 127), (-39, 127), (-42, 127), (-45, 127), (-49, 127),
    (-53, 127), (-56, 127), (-60, 127), (-64, 127), (-68, 127), (-72, 127), (-76, 127), (-80, 127),
    (-85, 127), (-89, 127), (-94, 127), (-99, 127), (-104, 127), (-110, 127), (-115, 127), (-121, 127),
    (-127, 127), (-127, 121), (-127, 115), (-127, 110), (-127, 104), (-127, 99), (-127, 94), (-127, 89),
    (-127, 85), (-127, 80), (-127, 76), (-127, 72), (-127, 68), (-127, 64), (-127, 60), (-127, 56),
    (-127, 53), (-127, 49), (-127, 45), (-127, 42), (-127, 39), (-127, 35), (-127, 32), (-127, 29),
    (-127, 25), (-127, 22), (-127, 19), (-127, 16), (-127, 13), (-127, 9), (-127, 6), (-127, 3),
    (-127, 0), (-127, -3), (-127, -6), (-127, -9), (-127, -13), (-127, -16), (-127, -19), (-127, -22),
    (-127, -25), (-127, -29), (-127, -32), (-127, -35), (-127, -39), (-127, -42), (-127, -45), (-127, -49),
    (-127, -53), (-127, -56), (-127, -60), (-127, -64), (-127, -68), (-127, -72), (-127, -76), (-127, -80),
    (-127, -85), (-127, -89), (-127, -94), (-127, -99), (-127, -104), (-127, -110), (-127, -115), (-127, -121),
    (-127, -127), (-121, -127), (-115, -127), (-110, -127), (-104, -127), (-99, -127), (-94, -127), (-89, -127),
    (-85, -127), (-80, -127), (-76, -127), (-72, -127), (-68, -127), (-64, -127), (-60, -127), (-56, -127),
    (-53, -127), (-49, -127), (-45, -127), (-42, -127), (-39, -127), (-35, -127), (-32, -127), (-29, -127),
    (-25, -127), (-22, -127), (-19, -127), (-16, -127), (-13, -127), (-9, -127), (-6, -127), (-3, -127),
    (0, -127), (3, -127), (6, -127), (9, -127), (13, -127), (16, -127), (19, -127), (22, -127),
    (25, -127), (29, -127), (32, -127), (35, -127), (39, -127), (42, -127), (45, -127), (49, -127),
    (53, -127), (56, -127), (60, -127), (64, -127), (68, -127), (72, -127), (76, -127), (80, -127),
    (85, -127), (89, -127), (94, -127), (99, -127), (104, -127), (110, -127), (115, -127), (121, -127),
    (127, -127), (127, -121), (127, -115), (127, -110), (127, -104), (127, -99), (127, -94), (127, -89),
    (127, -85), (127, -80), (127, -76), (127, -72), (127, -68), (127, -64), (127, -60), (127, -56),
    (127, -53), (127, -49), (127, -45), (127, -42), (127, -39), (127, -35), (127, -32), (127, -29),
    (127, -25), (127, -22), (127, -19), (127, -16), (127, -13), (127, -9), (127, -6), (127, -3),
];

/// Quantise a deadzone-scaled vector (-127..=127 per axis) into
/// `(direction sector, speed)`. Speed is the larger axis magnitude (0..=127),
/// so full deflection is 127 on every heading. `(0, 0)` is neutral.
#[inline]
pub fn encode_stick(x: i16, y: i16) -> (u8, u8) {
    let x = (x as i32).clamp(-127, 127);
    let y = (y as i32).clamp(-127, 127);
    if x == 0 && y == 0 {
        return (0, 0);
    }
    let ax = x.abs();
    let ay = y.abs();
    let speed = ax.max(ay) as u8;
    let a = if ax >= ay {
        OCT[((ay * 128) / ax) as usize] as i32
    } else {
        OCT[((ax * 128) / ay) as usize] as i32
    };
    let d = if ax >= ay {
        if x >= 0 {
            if y >= 0 {
                a
            } else {
                256 - a
            }
        } else if y >= 0 {
            128 - a
        } else {
            128 + a
        }
    } else if y >= 0 {
        if x >= 0 {
            64 - a
        } else {
            64 + a
        }
    } else if x >= 0 {
        192 + a
    } else {
        192 - a
    };
    ((d & 255) as u8, speed)
}

/// Reconstruct the deadzone-scaled vector for a semantic stick state.
#[inline]
pub fn decode_stick(dir: u8, speed: u8) -> (i16, i16) {
    let s = if speed > 127 { 127 } else { speed } as i32;
    if s == 0 {
        return (0, 0);
    }
    let (ux, uy) = DIRS[dir as usize];
    let round = |v: i32| -> i16 {
        let p = v * s;
        if p >= 0 {
            ((p + 63) / 127) as i16
        } else {
            ((p - 63) / 127) as i16
        }
    };
    (round(ux as i32), round(uy as i32))
}

fn uleb_size(mut v: u32) -> usize {
    let mut n = 1;
    while v >= 0x80 {
        v >>= 7;
        n += 1;
    }
    n
}

/// Encode the buttons and semantic stick fields as a change-event stream.
/// Each event header packs the 5-bit changed-field mask and the skip count
/// when it is 0..=6; skip 7 is an escape followed by a LEB128 skip count.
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

    fn split(&self, state: FrameState) -> (u8, usize) {
        let p = self.prev;
        let mut mask = 0u8;
        let mut fields = 0usize;
        if state.buttons != p.buttons {
            mask |= 1;
            fields += 2;
        }
        let mut i = 0;
        while i < 4 {
            if state.sticks[i] != p.sticks[i] {
                mask |= 1 << (i + 1);
                fields += 1;
            }
            i += 1;
        }
        (mask, fields)
    }

    /// Bytes `push` would append for `state` (0 when it only advances skip).
    pub fn bytes_needed(&self, state: FrameState) -> usize {
        let (mask, fields) = self.split(state);
        if mask == 0 {
            return 0;
        }
        1 + if self.skip >= 7 {
            uleb_size(self.skip)
        } else {
            0
        } + fields
    }

    /// Append one frame's event fields. Returns false, changing nothing, if
    /// the event would not fit before `out.len()`.
    #[inline(never)]
    #[optimize(size)]
    pub fn push(&mut self, out: &mut [u8], state: FrameState) -> bool {
        let (mask, fields) = self.split(state);
        if mask == 0 {
            self.skip = self.skip.saturating_add(1);
            return true;
        }
        let skip = self.skip;
        let extra = if skip >= 7 { uleb_size(skip) } else { 0 };
        let add = 1 + extra + fields;
        let Some(end) = self.len.checked_add(add) else {
            return false;
        };
        if end > out.len() {
            return false;
        }
        let mut at = self.len;
        if skip < 7 {
            out[at] = ((skip as u8) << 5) | mask;
            at += 1;
        } else {
            out[at] = (7 << 5) | mask;
            at += 1;
            let mut v = skip;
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
        }
        if mask & 1 != 0 {
            let x = state.buttons ^ self.prev.buttons;
            out[at] = x as u8;
            out[at + 1] = (x >> 8) as u8;
            at += 2;
        }
        let mut i = 0;
        while i < 4 {
            if mask & (1 << (i + 1)) != 0 {
                out[at] = state.sticks[i];
                at += 1;
            }
            i += 1;
        }
        self.prev = state;
        self.skip = 0;
        self.len = end;
        true
    }
}

/// Run-length encoder for the per-frame `sim_n` sequence (value byte, then
/// LEB128 of run_len - 1).
#[derive(Copy, Clone)]
pub struct SimEncoder {
    pub prev: u8,
    pub run: u32,
    started: bool,
}

impl SimEncoder {
    pub const fn new() -> Self {
        SimEncoder {
            prev: 1,
            run: 0,
            started: false,
        }
    }

    /// Feed one frame's tick count; returns the completed run when the value
    /// changes.
    pub fn push(&mut self, sim_n: u8) -> Option<(u8, u32)> {
        if !self.started {
            self.started = true;
            self.prev = sim_n;
            self.run = 1;
            return None;
        }
        if sim_n == self.prev {
            self.run = self.run.saturating_add(1);
            None
        } else {
            let old = (self.prev, self.run);
            self.prev = sim_n;
            self.run = 1;
            Some(old)
        }
    }

    /// Close the final run, if any.
    pub fn finish(&mut self) -> Option<(u8, u32)> {
        if !self.started {
            return None;
        }
        self.started = false;
        Some((self.prev, self.run))
    }
}

/// Encode one sim run into `out[..n]` (needs 6 bytes).
#[optimize(size)]
pub fn encode_sim_run(value: u8, run: u32, out: &mut [u8; 6]) -> usize {
    out[0] = value;
    let mut v = run.saturating_sub(1);
    let mut at = 1usize;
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
    at
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DecodeStep {
    Frame(FrameState),
    End,
    Error,
}

/// Decode the event stream and the sim-tick RLE stream frame by frame.
#[derive(Copy, Clone)]
pub struct Decoder {
    pub at: usize,
    pub prev: FrameState,
    pub skip: u32,
    pub pending: Option<FrameState>,
    pub sim_at: usize,
    pub sim_left: u32,
    pub sim_value: u8,
    pub frames_done: u32,
    pub ticks_done: u32,
    pub frame_count: u32,
    pub sim_ticks_total: u32,
    pub raw_axes: bool,
    pub failed: bool,
}

impl Decoder {
    pub const fn new(frame_count: u32, sim_ticks_total: u32) -> Self {
        Self::new_mode(frame_count, sim_ticks_total, false)
    }

    pub const fn new_mode(frame_count: u32, sim_ticks_total: u32, raw_axes: bool) -> Self {
        Decoder {
            at: 0,
            prev: FrameState::NEUTRAL,
            skip: 0,
            pending: None,
            sim_at: 0,
            sim_left: 0,
            sim_value: 0,
            frames_done: 0,
            ticks_done: 0,
            frame_count,
            sim_ticks_total,
            raw_axes,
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
    fn next_sim(&mut self, sim: &[u8]) -> Option<u8> {
        if self.sim_left == 0 {
            if self.sim_at >= sim.len() {
                return None;
            }
            let value = sim[self.sim_at];
            self.sim_at += 1;
            let run_m1 = Self::read_uleb(sim, &mut self.sim_at)?;
            let run = run_m1.checked_add(1)?;
            let remaining = self.frame_count.saturating_sub(self.frames_done);
            if run > remaining {
                return None;
            }
            self.sim_value = value;
            self.sim_left = run;
        }
        self.sim_left -= 1;
        Some(self.sim_value)
    }

    #[inline(never)]
    #[optimize(size)]
    fn emit(&mut self, mut st: FrameState, sim: &[u8]) -> DecodeStep {
        let Some(sim_n) = self.next_sim(sim) else {
            return self.fail();
        };
        st.sim_n = sim_n;
        self.prev = st;
        self.frames_done = self.frames_done.wrapping_add(1);
        self.ticks_done = self.ticks_done.wrapping_add(sim_n as u32);
        DecodeStep::Frame(st)
    }

    /// Decode the next frame from the event stream and sim-tick stream. Once
    /// `frame_count` frames have been returned this returns End; malformed or
    /// overlong streams return Error and latch `failed`.
    #[inline(never)]
    #[optimize(size)]
    pub fn next_frame(&mut self, events: &[u8], sim: &[u8]) -> DecodeStep {
        if self.failed {
            return DecodeStep::Error;
        }
        if self.frames_done >= self.frame_count {
            return DecodeStep::End;
        }
        if self.pending.is_none() {
            if self.at >= events.len() {
                let st = self.prev;
                return self.emit(st, sim);
            }
            let mut at = self.at;
            let hdr = events[at];
            at += 1;
            let mask = hdr & 0x1f;
            if mask == 0 {
                return self.fail();
            }
            let code = hdr >> 5;
            let skip = if code < 7 {
                code as u32
            } else {
                let Some(s) = Self::read_uleb(events, &mut at) else {
                    return self.fail();
                };
                if s < 7 {
                    return self.fail();
                }
                s
            };
            if skip >= self.frame_count - self.frames_done {
                return self.fail();
            }
            let mut st = self.prev;
            if mask & 1 != 0 {
                if at + 2 > events.len() {
                    return self.fail();
                }
                st.buttons ^= get_u16(events, at);
                at += 2;
            }
            let mut i = 0;
            while i < 4 {
                if mask & (1 << (i + 1)) != 0 {
                    let Some(&b) = events.get(at) else {
                        return self.fail();
                    };
                    st.sticks[i] = b;
                    at += 1;
                }
                i += 1;
            }
            let bad_sticks = if self.raw_axes {
                // Signed i8 axes; -128 is not a deadzone-scaled output.
                st.sticks[0] == 128
                    || st.sticks[1] == 128
                    || st.sticks[2] == 128
                    || st.sticks[3] == 128
            } else {
                st.sticks[1] > 127
                    || st.sticks[3] > 127
                    || (st.sticks[1] == 0 && st.sticks[0] != 0)
                    || (st.sticks[3] == 0 && st.sticks[2] != 0)
            };
            if bad_sticks
                || (st.buttons == self.prev.buttons && st.sticks == self.prev.sticks)
            {
                return self.fail();
            }
            self.at = at;
            self.pending = Some(st);
            self.skip = skip;
        }
        if self.skip > 0 {
            self.skip -= 1;
            let st = self.prev;
            return self.emit(st, sim);
        }
        let Some(st) = self.pending.take() else {
            return self.fail();
        };
        self.emit(st, sim)
    }
}

/// Fully validate the event and sim-tick streams against the header counts.
#[inline(always)]
pub fn validate_stream(events: &[u8], sim: &[u8], frame_count: u32, sim_ticks: u32) -> bool {
    validate_stream_mode(events, sim, frame_count, sim_ticks, false)
}

/// `validate_stream` with the header's raw-axes stick mode.
#[inline(always)]
pub fn validate_stream_mode(
    events: &[u8],
    sim: &[u8],
    frame_count: u32,
    sim_ticks: u32,
    raw_axes: bool,
) -> bool {
    let mut d = Decoder::new_mode(frame_count, sim_ticks, raw_axes);
    let mut n = 0u32;
    loop {
        match d.next_frame(events, sim) {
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
        && d.at == events.len()
        && d.pending.is_none()
        && d.skip == 0
        && d.sim_at == sim.len()
        && d.sim_left == 0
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
