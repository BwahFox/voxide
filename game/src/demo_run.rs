//! PS1 demo glue: recording/playback state over the shared `save::BUF` and
//! idle `save::JOB` scratch, snapshot restore/prune, block-budget prompt,
//! recording stop screen, and card/CD demo loading. The pure format/codec
//! lives in `demo.rs`.

use crate::demo::{
    self, AudioEvent, Decoder, DecodeStep, Encoder, FrameState, Header, HEADER_LEN, AUDIO_CAP,
    AUDIO_REC, MAX_BLOCKS,
};
use crate::*;

const IDLE: u8 = 0;
const RECORDING: u8 = 1;
const PLAYING: u8 = 2;

static mut STATE: u8 = IDLE;
static mut INPUT_CAP: usize = 0;
static mut INPUT_LEN: usize = 0;
static mut AUDIO_LEN: usize = 0;
static mut FRAME_COUNT: u32 = 0;
static mut SIM_TICKS: u32 = 0;
static mut CHOSEN_BLOCKS: u8 = 1;
static mut SNAPSHOT_LEN: usize = 0;
static mut VISITED: [u8; demo::VISITED_BYTES] = [0; demo::VISITED_BYTES];
static mut ENC: Encoder = Encoder::new();
static mut SIM: demo::SimEncoder = demo::SimEncoder::new();
static mut SIM_LEN: usize = 0;
static mut PROFILE_X: u8 = 100;
static mut PROFILE_Y: u8 = 100;
static mut PROFILE_FLAGS: u8 = 0;
static mut FULL: bool = false;
static mut LAST_DIM: u8 = 0xFF;
static mut LAST_CX: i32 = i32::MAX;
static mut LAST_CZ: i32 = i32::MAX;

static mut DEC: Decoder = Decoder::new(0, 0);
static mut PLAY_INPUT_LEN: usize = 0;
static mut PLAY_SIM_OFF: usize = 0;
static mut PLAY_SIM_LEN: usize = 0;
static mut PLAY_AUDIO_OFF: usize = 0;
static mut PLAY_AUDIO_LEN: usize = 0;
static mut PLAY_AUDIO_POS: usize = 0;
static mut PLAY_CD: bool = false;
static mut PLAY_MODAL: bool = false;
static mut CHEAT_FLAGS: u16 = 0;
/// Normal virtual-creative inventory saved before a demo recording materialises
/// the catalogue into `INV`, restored when recording ends.
static mut SAVED_CREATIVE_INV: [u16; BLOCK_KINDS] = [0; BLOCK_KINDS];
static mut SAVED_CREATIVE_INV_VALID: bool = false;

pub(crate) fn recording() -> bool {
    unsafe { STATE == RECORDING }
}

pub(crate) fn playing() -> bool {
    unsafe { STATE == PLAYING }
}

/// True while a recording or demo playback drives semantic stick input.
pub(crate) fn input_semantic() -> bool {
    unsafe { STATE != IDLE }
}

pub(crate) fn look_speed_x() -> i32 {
    unsafe { PROFILE_X as i32 }
}

pub(crate) fn look_speed_y() -> i32 {
    unsafe { PROFILE_Y as i32 }
}

pub(crate) fn invert_y() -> bool {
    unsafe { PROFILE_FLAGS & demo::PROFILE_INVERT_Y != 0 }
}

pub(crate) fn sprint_toggle() -> bool {
    unsafe { PROFILE_FLAGS & demo::PROFILE_SPRINT_TOGGLE != 0 }
}

pub(crate) fn sneak_toggle() -> bool {
    unsafe { PROFILE_FLAGS & demo::PROFILE_SNEAK_TOGGLE != 0 }
}

pub(crate) fn bobbing() -> bool {
    unsafe { PROFILE_FLAGS & demo::PROFILE_BOBBING != 0 }
}

/// True while a demo's stick bytes are exact signed deadzone-scaled axes
/// (`PROFILE_RAW_AXES`, converted legacy demos) instead of semantic pairs.
pub(crate) fn raw_axes() -> bool {
    unsafe { PROFILE_FLAGS & demo::PROFILE_RAW_AXES != 0 }
}

pub(crate) fn input_used() -> usize {
    unsafe { INPUT_LEN }
}

pub(crate) fn input_cap() -> usize {
    unsafe { INPUT_CAP }
}

pub(crate) fn input_near_full() -> bool {
    unsafe { STATE == RECORDING && (INPUT_CAP - INPUT_LEN) < 16 }
}

/// Buttons of the last recorded event state (the encoder's baseline), so a
/// modal that is not part of the recorded stream cannot leak its pad into the
/// next gameplay frame's edge detector.
pub(crate) fn prev_buttons() -> ButtonState {
    if playing() {
        ButtonState::from_bits(unsafe { DEC.prev.buttons })
    } else {
        ButtonState::from_bits(unsafe { ENC.prev.buttons })
    }
}

/// True while a demo has modal-UI frames in its input stream.
pub(crate) fn modal_frames() -> bool {
    unsafe { PLAY_MODAL }
}

/// Stick movement (raw counts from the captured resting centre) needed to
/// count as a deliberate real-pad cancel during demo playback. The resting
/// centre is captured per pad so a worn or off-centre DualShock does not look
/// like input just because it is plugged in; the 60-count threshold matches the
/// largest gameplay deadzone setting, so a pad that only behaves at that
/// deadzone cannot cancel a demo from rest drift either.
const REAL_STICK_DZ: i32 = 60;
static mut REAL_STICK_CENTER: [u8; 4] = [128; 4];
static mut REAL_STICK_CENTER_VALID: bool = false;

/// Calibrate the resting stick centre from the pad at demo playback start.
#[inline(never)]
#[optimize(size)]
pub(crate) fn reset_real_input(state: &PadState) {
    unsafe {
        if state.mode.has_sticks() {
            let s = state.sticks;
            REAL_STICK_CENTER = [s.left_x, s.left_y, s.right_x, s.right_y];
            REAL_STICK_CENTER_VALID = true;
        } else {
            REAL_STICK_CENTER = [128; 4];
            REAL_STICK_CENTER_VALID = false;
        }
    }
}

/// Any real player input: a newly pressed button or a deliberate stick move
/// away from the pad's captured resting centre.
#[inline(never)]
#[optimize(size)]
pub(crate) fn real_input(state: &PadState, prev: ButtonState) -> bool {
    use psx_pad::PadMode;
    match state.mode {
        PadMode::Disconnected => {
            unsafe { REAL_STICK_CENTER_VALID = false };
            return false;
        }
        PadMode::Unknown => return false,
        PadMode::Digital | PadMode::Analog | PadMode::Config | PadMode::Negcon => {}
    }
    if state.buttons.bits() & !prev.bits() != 0 {
        return true;
    }
    if !state.mode.has_sticks() {
        return false;
    }
    let s = state.sticks;
    unsafe {
        if !REAL_STICK_CENTER_VALID {
            REAL_STICK_CENTER = [s.left_x, s.left_y, s.right_x, s.right_y];
            REAL_STICK_CENTER_VALID = true;
            return false;
        }
        let c = REAL_STICK_CENTER;
        let moved = |v: u8, centre: u8| (v as i32 - centre as i32).abs() > REAL_STICK_DZ;
        moved(s.left_x, c[0])
            || moved(s.left_y, c[1])
            || moved(s.right_x, c[2])
            || moved(s.right_y, c[3])
    }
}

/// Pad buttons for one frame of a modal UI (sign read/editor).
/// Recording appends a `sim_n = 0` frame to the input stream; playback
/// consumes the next recorded frame and aborts on any real pad input.
/// `None` means playback must exit the demo.
#[inline(never)]
#[optimize(size)]
pub(crate) fn modal_pad(state: &PadState, real_prev: &mut ButtonState) -> Option<ButtonState> {
    if playing() {
        if real_input(state, *real_prev) {
            return None;
        }
        *real_prev = state.buttons;
        return next_playback_frame().map(|st| ButtonState::from_bits(st.buttons));
    }
    if recording() {
        let st = FrameState::with_buttons(state.buttons.bits(), 0);
        let _ = record_frame(st);
    }
    Some(state.buttons)
}

pub(crate) fn frames() -> u32 {
    unsafe { FRAME_COUNT }
}

pub(crate) fn sim_ticks() -> u32 {
    unsafe { SIM_TICKS }
}

/// Put a normal virtual-creative session back after a demo recording that
/// materialised the catalogue for its snapshot. No-op for survival or for a
/// save that was already a materialised creative inventory before recording.
#[inline(never)]
#[optimize(size)]
fn restore_recording_creative_inv() {
    if unsafe { SAVED_CREATIVE_INV_VALID } {
        unsafe {
            INV = SAVED_CREATIVE_INV;
            SAVED_CREATIVE_INV_VALID = false;
        }
        crate::mode::set_creative_inv(false);
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn reset_session() {
    restore_recording_creative_inv();
    crate::layout::reset();
    unsafe {
        STATE = IDLE;
        INPUT_CAP = 0;
        INPUT_LEN = 0;
        AUDIO_LEN = 0;
        FRAME_COUNT = 0;
        SIM_TICKS = 0;
        CHOSEN_BLOCKS = 1;
        SNAPSHOT_LEN = 0;
        VISITED = [0; demo::VISITED_BYTES];
        ENC = Encoder::new();
        SIM = demo::SimEncoder::new();
        SIM_LEN = 0;
        PROFILE_X = 100;
        PROFILE_Y = 100;
        PROFILE_FLAGS = 0;
        FULL = false;
        LAST_DIM = 0xFF;
        LAST_CX = i32::MAX;
        LAST_CZ = i32::MAX;
        DEC = Decoder::new(0, 0);
        PLAY_INPUT_LEN = 0;
        PLAY_SIM_OFF = 0;
        PLAY_SIM_LEN = 0;
        PLAY_AUDIO_OFF = 0;
        PLAY_AUDIO_LEN = 0;
        PLAY_AUDIO_POS = 0;
        PLAY_CD = false;
        PLAY_MODAL = false;
        CHEAT_FLAGS = 0;
        REAL_STICK_CENTER = [128; 4];
        REAL_STICK_CENTER_VALID = false;
    }
    if !save::busy() {
        save::reset_demo_scratch();
    }
}

/// Capture the session cheat state that is not in the VOXS snapshot.
pub(crate) fn capture_cheats(player: &Player) -> u16 {
    let mut f = 0u16;
    if cheat::god() {
        f |= demo::FLAG_CHEAT_GOD;
    }
    if cheat::hud_hidden() {
        f |= demo::FLAG_CHEAT_HUD;
    }
    if player.fly {
        f |= demo::FLAG_CHEAT_FLY;
    }
    f
}

/// Restore the session cheat toggles from a demo header flag word.
fn apply_cheats(player: &mut Player, flags: u16) {
    cheat::restore_flags(
        flags & demo::FLAG_CHEAT_GOD != 0,
        flags & demo::FLAG_CHEAT_HUD != 0,
    );
    player.fly = flags & demo::FLAG_CHEAT_FLY != 0;
    player.fly_tap = 0;
    if player.fly {
        player.vy = 0;
    }
}

/// Start recording with the full snapshot already serialized into JOB
/// scratch. Reserves the BUF layout and marks the starting loaded ring.
#[inline(never)]
#[optimize(size)]
pub(crate) fn begin_recording(
    player: &mut Player,
    snapshot_len: usize,
    blocks: u8,
    cheats: u16,
) -> bool {
    if save::busy() || playing() || blocks == 0 || blocks as usize > MAX_BLOCKS {
        return false;
    }
    let Some(cap) = demo::input_cap(blocks as usize, snapshot_len) else {
        return false;
    };
    let total = HEADER_LEN + cap + AUDIO_CAP + snapshot_len;
    if total > demo::payload_capacity(blocks as usize)
        || total > save::card_buf().len()
        || snapshot_len > save::demo_snapshot_scratch().len()
    {
        return false;
    }
    unsafe {
        STATE = RECORDING;
        INPUT_CAP = cap;
        ENC = Encoder::new();
        SIM = demo::SimEncoder::new();
        SIM_LEN = 0;
        PROFILE_X = crate::SET_LOOK_PCT.clamp(25, 200) as u8;
        PROFILE_Y = crate::SET_LOOK_PCT_Y.clamp(25, 200) as u8;
        PROFILE_FLAGS = 0;
        if crate::SET_INVERT_Y {
            PROFILE_FLAGS |= demo::PROFILE_INVERT_Y;
        }
        if crate::SET_SPRINT_TOGGLE {
            PROFILE_FLAGS |= demo::PROFILE_SPRINT_TOGGLE;
        }
        if crate::SET_SNEAK_TOGGLE {
            PROFILE_FLAGS |= demo::PROFILE_SNEAK_TOGGLE;
        }
        if crate::SET_BOBBING {
            PROFILE_FLAGS |= demo::PROFILE_BOBBING;
        }
        INPUT_LEN = 0;
        AUDIO_LEN = 0;
        FRAME_COUNT = 0;
        SIM_TICKS = 0;
        CHOSEN_BLOCKS = blocks;
        SNAPSHOT_LEN = snapshot_len;
        FULL = false;
        VISITED = [0; demo::VISITED_BYTES];
        LAST_DIM = 0xFF;
        LAST_CX = i32::MAX;
        LAST_CZ = i32::MAX;
        DEC = Decoder::new(0, 0);
        PLAY_CD = false;
        CHEAT_FLAGS = cheats & demo::FLAG_CHEAT_MASK;
    }
    apply_cheats(player, unsafe { CHEAT_FLAGS });
    note_position(player.x, player.z, world::dimension());
    true
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn record_frame(state: FrameState) -> bool {
    if !recording() || unsafe { FULL } {
        return false;
    }
    let buf = save::card_buf();
    let base = HEADER_LEN;
    let cap = unsafe { INPUT_CAP };
    let snap_len = unsafe { SNAPSHOT_LEN };
    let event_len = unsafe { ENC.len };
    let sim_len = unsafe { SIM_LEN };
    let enc_need = unsafe { ENC.bytes_needed(state) };
    let mut next_sim = unsafe { SIM };
    let mut run_buf = [0u8; 6];
    let sim_add = match next_sim.push(state.sim_n) {
        Some((value, run)) => demo::encode_sim_run(value, run, &mut run_buf),
        None => 0,
    };
    let Some(total) = event_len
        .checked_add(enc_need)
        .and_then(|v| v.checked_add(sim_len))
        .and_then(|v| v.checked_add(sim_add))
    else {
        unsafe { FULL = true };
        return false;
    };
    let scratch = save::demo_snapshot_scratch();
    let Some(sim_end) = snap_len.checked_add(sim_len).and_then(|v| v.checked_add(sim_add)) else {
        unsafe { FULL = true };
        return false;
    };
    if total > cap || sim_end > scratch.len() {
        unsafe { FULL = true };
        return false;
    }
    // Event bytes grow up from HEADER_LEN in BUF; the sim-tick RLE grows
    // forward after the snapshot in JOB scratch, so both streams keep their
    // chronological order while recording.
    let out = &mut buf[base..base + cap];
    if !unsafe { ENC.push(out, state) } {
        unsafe { FULL = true };
        return false;
    }
    if sim_add != 0 {
        let scratch = save::demo_snapshot_scratch();
        let at = snap_len + sim_len;
        scratch[at..at + sim_add].copy_from_slice(&run_buf[..sim_add]);
    }
    unsafe {
        SIM = next_sim;
        SIM_LEN = sim_len + sim_add;
        INPUT_LEN = ENC.len + SIM_LEN;
        FRAME_COUNT = FRAME_COUNT.wrapping_add(1);
        SIM_TICKS = SIM_TICKS.wrapping_add(state.sim_n as u32);
    }
    true
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn note_position(x: i32, z: i32, dim: u8) {
    if !recording() {
        return;
    }
    let cx = crate::world_to_block_x(x) >> 4;
    let cz = crate::world_to_block_z(z) >> 4;
    unsafe {
        if dim == LAST_DIM && cx == LAST_CX && cz == LAST_CZ {
            return;
        }
        LAST_DIM = dim;
        LAST_CX = cx;
        LAST_CZ = cz;
        demo::mark_ring(&mut VISITED, dim, cx, cz);
    }
}

/// Record one jukebox command in the 256-byte side table. Returns false when
/// the table is full; the take stays valid and further commands are ignored.
#[inline(never)]
#[optimize(size)]
pub(crate) fn record_audio(frame: u32, cmd: u8, a: u8, b: u8) -> bool {
    if !recording() {
        return false;
    }
    let off = HEADER_LEN + unsafe { INPUT_CAP } + unsafe { AUDIO_LEN };
    let buf = save::card_buf();
    if off + AUDIO_REC > HEADER_LEN + unsafe { INPUT_CAP } + AUDIO_CAP
        || off + AUDIO_REC > buf.len()
    {
        return false;
    }
    let e = AudioEvent { frame, cmd, a, b };
    if !demo::encode_audio(&e, &mut buf[off..off + AUDIO_REC]) {
        return false;
    }
    unsafe { AUDIO_LEN += AUDIO_REC };
    true
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn cancel_recording() {
    reset_session();
}

/// Prune the JOB snapshot to visited chunks, assemble one contiguous demo
/// file in BUF and seal its header/checksum. Recording ends on success.
#[inline(never)]
#[optimize(size)]
pub(crate) fn assemble_recording() -> Option<usize> {
    if !recording() {
        return None;
    }
    let full_snap = unsafe { SNAPSHOT_LEN };
    let cap = unsafe { INPUT_CAP };
    let event_len = unsafe { ENC.len };
    let mut sim_len = unsafe { SIM_LEN };
    let mut sim = unsafe { SIM };
    if let Some((value, run)) = sim.finish() {
        let mut run_buf = [0u8; 6];
        let n = demo::encode_sim_run(value, run, &mut run_buf);
        if event_len + sim_len + n > cap {
            return None;
        }
        let scratch = save::demo_snapshot_scratch();
        let at = full_snap + sim_len;
        if at + n > scratch.len() {
            return None;
        }
        scratch[at..at + n].copy_from_slice(&run_buf[..n]);
        sim_len += n;
    }
    let input_len = event_len + sim_len;
    if input_len > cap {
        return None;
    }
    let audio_len = unsafe { AUDIO_LEN };
    let audio_off = HEADER_LEN + cap;
    let blocks = unsafe { CHOSEN_BLOCKS } as usize;
    if HEADER_LEN + input_len + audio_len + full_snap > demo::payload_capacity(blocks)
        || full_snap + sim_len > save::demo_snapshot_scratch().len()
    {
        return None;
    }
    // Prune the snapshot in place in JOB; the sim-tick stream lives right
    // after the full snapshot there and pruning never touches it.
    let pruned_len = {
        let scratch = save::demo_snapshot_scratch();
        if full_snap > scratch.len() {
            return None;
        }
        let bits = unsafe { &*core::ptr::addr_of!(VISITED) };
        save::prune_payload_in_place(&mut scratch[..full_snap], |dim, cx, cz| {
            demo::is_visited(bits, dim, cx, cz)
        })
        .unwrap_or(full_snap)
    };
    let total = HEADER_LEN + input_len + audio_len + pruned_len;
    if total > demo::payload_capacity(blocks) || total > save::card_buf().len() {
        return None;
    }
    let buf = save::card_buf();
    if sim_len != 0 {
        let scratch = save::demo_snapshot_scratch();
        buf[HEADER_LEN + event_len..HEADER_LEN + input_len]
            .copy_from_slice(&scratch[full_snap..full_snap + sim_len]);
    }
    if audio_len != 0 {
        buf.copy_within(audio_off..audio_off + audio_len, HEADER_LEN + input_len);
    }
    let snap_at = HEADER_LEN + input_len + audio_len;
    {
        let scratch = save::demo_snapshot_scratch();
        buf[snap_at..snap_at + pruned_len].copy_from_slice(&scratch[..pruned_len]);
    }
    let mut h = Header::EMPTY;
    h.flags = (if audio_len != 0 { demo::FLAG_AUDIO } else { 0 })
        | demo::FLAG_MODAL_FRAMES
        | unsafe { CHEAT_FLAGS };
    h.frame_count = unsafe { FRAME_COUNT };
    h.sim_ticks = unsafe { SIM_TICKS };
    h.input_len = event_len as u16;
    h.sim_len = sim_len as u16;
    h.audio_len = audio_len as u16;
    h.snapshot_len = pruned_len as u32;
    h.world_name = save::current_name();
    h.slot = 0;
    h.look_speed_x = unsafe { PROFILE_X };
    h.look_speed_y = unsafe { PROFILE_Y };
    h.profile_flags = unsafe { PROFILE_FLAGS };
    h.layout = crate::layout::current_id();
    let mut hdr = [0u8; HEADER_LEN];
    demo::write_header(&mut hdr, &h);
    buf[..HEADER_LEN].copy_from_slice(&hdr);
    if !demo::seal(buf, total) {
        return None;
    }
    unsafe {
        STATE = IDLE;
        INPUT_CAP = 0;
        INPUT_LEN = 0;
        AUDIO_LEN = 0;
        FRAME_COUNT = 0;
        SIM_TICKS = 0;
        SIM = demo::SimEncoder::new();
        SIM_LEN = 0;
    }
    restore_recording_creative_inv();
    save::reset_demo_scratch();
    Some(total)
}

// ---- Playback --------------------------------------------------------------

/// Begin replaying the validated demo file currently in BUF.
#[inline(never)]
#[optimize(size)]
fn start_playback(h: Header, source_cd: bool) {
    let input_len = h.input_len as usize;
    let sim_len = h.sim_len as usize;
    unsafe {
        DEC = Decoder::new_mode(
            h.frame_count,
            h.sim_ticks,
            h.profile_flags & demo::PROFILE_RAW_AXES != 0,
        );
        PLAY_INPUT_LEN = input_len;
        PLAY_SIM_OFF = HEADER_LEN + input_len;
        PLAY_SIM_LEN = sim_len;
        PLAY_AUDIO_OFF = HEADER_LEN + input_len + sim_len;
        PLAY_AUDIO_LEN = h.audio_len as usize;
        PLAY_AUDIO_POS = 0;
        PLAY_CD = source_cd;
        PLAY_MODAL = h.flags & demo::FLAG_MODAL_FRAMES != 0;
        PROFILE_X = h.look_speed_x;
        PROFILE_Y = h.look_speed_y;
        PROFILE_FLAGS = h.profile_flags;
        STATE = PLAYING;
    }
}

/// Decode the next recorded gameplay frame, or None at the end / on a bad
/// stream (the caller returns to the title).
#[inline(never)]
#[optimize(size)]
pub(crate) fn next_playback_frame() -> Option<FrameState> {
    if !playing() {
        return None;
    }
    let buf = save::card_buf();
    let input_len = unsafe { PLAY_INPUT_LEN };
    let sim_off = unsafe { PLAY_SIM_OFF };
    let sim_len = unsafe { PLAY_SIM_LEN };
    if sim_off.checked_add(sim_len).map_or(true, |e| e > buf.len())
        || HEADER_LEN + input_len > buf.len()
    {
        return None;
    }
    let events = &buf[HEADER_LEN..HEADER_LEN + input_len];
    let sim = &buf[sim_off..sim_off + sim_len];
    let dec = unsafe { &mut *core::ptr::addr_of_mut!(DEC) };
    match dec.next_frame(events, sim) {
        DecodeStep::Frame(st) => Some(st),
        DecodeStep::End | DecodeStep::Error => None,
    }
}

/// Apply any recorded jukebox commands at `frame` (called once per playback
/// frame).
#[inline(never)]
#[optimize(size)]
pub(crate) fn apply_audio_at(frame: u32) {
    if !playing() {
        return;
    }
    let buf = save::card_buf();
    let off = unsafe { PLAY_AUDIO_OFF };
    let len = unsafe { PLAY_AUDIO_LEN };
    let mut pos = unsafe { PLAY_AUDIO_POS };
    if off + len > buf.len() || len % AUDIO_REC != 0 {
        return;
    }
    while pos + AUDIO_REC <= len {
        let Some(e) = demo::decode_audio(&buf[off + pos..off + pos + AUDIO_REC]) else {
            break;
        };
        if e.frame > frame {
            break;
        }
        match e.cmd {
            demo::AUDIO_STOP => music::jukebox_stop(),
            demo::AUDIO_PLAY => music::jukebox_play(music::SRC_GAME, e.a, e.b),
            _ => {}
        }
        pos += AUDIO_REC;
    }
    unsafe { PLAY_AUDIO_POS = pos };
}

// ---- Shared snapshot restore ----------------------------------------------

fn reset_transient() {
    mob::reset_session();
    tnt::reset_session();
    world::reset_session();
    weather::reset();
    clear_world_entities();
    torch_forget();
    unsafe { redstone::reset() };
    sleep::cancel();
    bow::reset();
    cheat::reset();
    equip::reset();
    grid::reset();
    inv::inventory_open_grid();
    inv::inventory_open(crate::AIR);
    inv::container_open();
    crate::reset_runtime_state();
}

/// Restore a VOXS payload slice into the live world exactly as a card load
/// does, starting from a cold transient simulation state. Used by the clean
/// recording start and both demo playback paths.
#[inline(never)]
#[optimize(size)]
pub(crate) fn restore_snapshot(
    player: &mut Player,
    day: &mut u32,
    fb: &mut screen::Screen,
    font: &FontAtlas,
    payload: &[u8],
    kind: loading::Kind,
) -> Result<(u8, save::WorldMeta), save::LoadError> {
    settle_gpu();
    music::jukebox_stop();
    loading::set_kind(kind);
    present_loading(fb, font, 0, 1);
    if !save::payload_valid(payload) {
        return Err(save::LoadError::Unreadable);
    }
    reset_transient();
    let Some((dim, meta)) = save::load_payload(player, payload) else {
        return Err(save::LoadError::Unreadable);
    };
    crate::restore_world_state(player, day, fb, font, dim, &meta);
    Ok((dim, meta))
}

// ---- Card preflight and recording size prompt ------------------------------

#[inline(never)]
#[optimize(size)]
fn block_prompt(
    min_blocks: usize,
    max_blocks: usize,
    free: usize,
    snapshot_len: usize,
    font: &FontAtlas,
    fb: &mut screen::Screen,
) -> Option<u8> {
    settle_gpu();
    let mut chosen = min_blocks;
    let mut prev = poll_pad().buttons;
    let mut buf = [0u8; 48];
    loop {
        sfx::tick();
        music::tick();
        let pad = poll_pad().buttons;
        if pad.pressed_since(prev, button::CIRCLE) {
            sfx::blip();
            return None;
        }
        if pad.pressed_since(prev, button::LEFT) && chosen > min_blocks {
            chosen -= 1;
            sfx::blip();
        }
        if pad.pressed_since(prev, button::RIGHT) && chosen < max_blocks {
            chosen += 1;
            sfx::blip();
        }
        if pad.pressed_since(prev, button::CROSS) {
            sfx::confirm();
            return Some(chosen as u8);
        }
        prev = pad;
        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, 320, 240, 0x18, 0x14, 0x10);
        crate::immediate_text(font, 28, "RECORD DEMO", white);
        let mut ln = 0usize;
        crate::push_bytes(&mut buf, &mut ln, b"RECORDING SIZE: ");
        crate::push_i32(&mut buf, &mut ln, chosen as i32);
        crate::push_bytes(&mut buf, &mut ln, b" BLOCKS (MAX ");
        crate::push_i32(&mut buf, &mut ln, max_blocks as i32);
        crate::push_bytes(&mut buf, &mut ln, b")");
        let line = unsafe { core::str::from_utf8_unchecked(&buf[..ln]) };
        crate::immediate_text(font, 68, line, amber);
        let mut ln = 0usize;
        crate::push_bytes(&mut buf, &mut ln, b"FREE ");
        crate::push_i32(&mut buf, &mut ln, free as i32);
        crate::push_bytes(&mut buf, &mut ln, b"  SNAPSHOT ");
        crate::push_i32(&mut buf, &mut ln, snapshot_len as i32);
        crate::push_bytes(&mut buf, &mut ln, b"  INPUT ");
        crate::push_i32(&mut buf, &mut ln, demo::input_cap(chosen, snapshot_len).unwrap_or(0) as i32);
        let line = unsafe { core::str::from_utf8_unchecked(&buf[..ln]) };
        crate::immediate_text(font, 88, line, grey);
        crate::immediate_text(font, 210, "< >: SIZE   X: START   O: BACK", white);
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}

/// Pause > RECORD DEMO flow: preflight disc/card/world, serialize the full
/// snapshot into JOB, let the player choose the block budget, clean-reload
/// from the snapshot and start capture. Returns true when recording began.
#[inline(never)]
#[optimize(size)]
pub(crate) fn start_recording_flow(
    player: &mut Player,
    day: &mut u32,
    fb: &mut screen::Screen,
    font: &FontAtlas,
) -> bool {
    if save::busy() || recording() || playing() {
        return false;
    }
    crate::layout::reset();
    if save::world_regions() >= 2 {
        unsafe { OPT_MSG = "DEMO NEEDS AN ENDLESS WORLD" };
        sfx::blip();
        return false;
    }
    if !music::disc_is_game() {
        unsafe { OPT_MSG = "INSERT GAME DISC TO RECORD DEMO" };
        sfx::blip();
        return false;
    }
    let card = save::demos();
    if !card.card {
        unsafe { OPT_MSG = "INSERT A FORMATTED MEMORY CARD" };
        sfx::blip();
        return false;
    }
    let free = card.free;
    let snapshot_len = {
        let scratch = save::demo_snapshot_scratch();
        save::serialize_into(scratch, player, *day)
    };
    if snapshot_len > save::demo_snapshot_scratch().len() {
        unsafe { OPT_MSG = "WORLD TOO LARGE FOR DEMO" };
        sfx::blip();
        return false;
    }
    let Some(min_blocks) = demo::min_blocks(snapshot_len) else {
        unsafe { OPT_MSG = "WORLD TOO LARGE FOR DEMO" };
        sfx::blip();
        return false;
    };
    let max_blocks = MAX_BLOCKS.min(free);
    if max_blocks < min_blocks {
        unsafe { OPT_MSG = "MEMORY CARD FULL" };
        sfx::blip();
        return false;
    }
    let Some(chosen) = block_prompt(min_blocks, max_blocks, free, snapshot_len, font, fb) else {
        save::reset_demo_scratch();
        return false;
    };
    // A normal creative world uses the live virtual catalogue; materialise it
    // only for the demo snapshot (and restore the original INV when the take
    // ends). A save that is already materialised stays as it is.
    let materialize_creative = mode::creative() && !mode::creative_inv();
    if materialize_creative {
        unsafe {
            SAVED_CREATIVE_INV = INV;
            SAVED_CREATIVE_INV_VALID = true;
        }
    }
    let cheats = capture_cheats(player);
    let scratch = save::demo_snapshot_scratch();
    let payload = &scratch[..snapshot_len];
    if restore_snapshot(
        player,
        day,
        fb,
        font,
        payload,
        loading::Kind::DemoPrep,
    )
    .is_err()
    {
        restore_recording_creative_inv();
        save::reset_demo_scratch();
        unsafe { OPT_MSG = "DEMO PREPARATION FAILED" };
        return false;
    }
    if materialize_creative {
        inv::stock_creative();
        let scratch = save::demo_snapshot_scratch();
        let materialized_len = save::serialize_into(scratch, player, *day);
        if materialized_len != snapshot_len {
            restore_recording_creative_inv();
            save::reset_demo_scratch();
            unsafe { OPT_MSG = "DEMO PREPARATION FAILED" };
            return false;
        }
    }
    if !begin_recording(player, snapshot_len, chosen, cheats) {
        restore_recording_creative_inv();
        save::reset_demo_scratch();
        unsafe { OPT_MSG = "DEMO PREPARATION FAILED" };
        return false;
    }
    true
}

// ---- Recording stop/save screen -------------------------------------------

fn result_toast(msg: &'static str) {
    unsafe {
        EQUIP_MSG = msg;
        EQUIP_T = 180;
        OPT_MSG = msg;
    }
}

#[inline(never)]
#[optimize(size)]
fn save_recording_behind_screen(fb: &mut screen::Screen, font: &FontAtlas) -> save::Outcome {
    let Some(len) = assemble_recording() else {
        // Never leave the take half-live in BUF/JOB after the stop screen
        // closes; the failed take is discarded and the caller may continue.
        cancel_recording();
        return save::Outcome::Failed;
    };
    if !save::begin_demo_write(len) {
        cancel_recording();
        return save::Outcome::Failed;
    }
    settle_gpu();
    loading::set_kind(loading::Kind::DemoSave);
    loop {
        loading::draw(
            font,
            unsafe { &BLOCK_TEX },
            save::progress() as usize,
            256,
            world::load_stage(),
            interrupts::vblank_count(),
        );
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
        if let Some(o) = save::pump() {
            return o;
        }
    }
}

/// One modal for recording actions. Returns the chosen row: 0 resume/save,
/// 1 save/discard, 2 discard/cancel depending on `kind` (0 stop, 1 full, 2
/// card action).
#[inline(never)]
#[optimize(size)]
fn rec_choice(kind: u8, fb: &mut screen::Screen, font: &FontAtlas) -> usize {
    settle_gpu();
    const NORMAL: [&str; 3] = ["RESUME RECORDING", "STOP AND SAVE", "DISCARD"];
    const FULL: [&str; 3] = ["STOP AND SAVE", "DISCARD", ""];
    const CARD: [&str; 3] = ["SAVE DEMO FIRST", "DISCARD DEMO", "CANCEL"];
    let labels = match kind { 0 => &NORMAL, 1 => &FULL, _ => &CARD };
    let rows = if kind == 1 { 2 } else { 3 };
    let mut sel = 0usize;
    let mut prev = poll_pad().buttons;
    let mut msg = "";
    let mut text = [0u8; 64];
    loop {
        sfx::tick();
        music::tick();
        let pad = poll_pad().buttons;
        let disc_ok = kind == 2 || music::disc_is_game();
        if pad.pressed_since(prev, button::UP) {
            sel = if sel == 0 { rows - 1 } else { sel - 1 };
            sfx::blip();
        }
        if pad.pressed_since(prev, button::DOWN) {
            sel = (sel + 1) % rows;
            sfx::blip();
        }
        if pad.pressed_since(prev, button::CIRCLE) {
            if kind == 2 {
                sfx::blip();
                return 2;
            }
            if kind == 1 {
                sfx::blip();
                return 1;
            }
            if disc_ok {
                sfx::blip();
                return 0;
            }
            msg = "INSERT GAME DISC TO RESUME";
            sfx::blip();
        }
        if pad.pressed_since(prev, button::CROSS) {
            if kind == 0 && sel == 0 {
                if disc_ok {
                    sfx::blip();
                    return 0;
                }
                msg = "INSERT GAME DISC TO RESUME";
                sfx::blip();
            } else {
                sfx::confirm();
                return sel;
            }
        }
        prev = pad;
        let white = (0xF0, 0xF0, 0xF0);
        let grey = (0x90, 0x90, 0x98);
        let amber = (0xFF, 0xD0, 0x60);
        gpu::draw_rect_flat(0, 0, 320, 240, 0x18, 0x14, 0x10);
        crate::immediate_text(
            font,
            28,
            match kind { 0 => "STOP RECORDING?", 1 => "DEMO BUFFER FULL", _ => "RECORDING ACTIVE" },
            white,
        );
        if kind == 2 {
            crate::immediate_text(font, 56, "THE CARD ACTION NEEDS THE DEMO SPACE.", grey);
        } else {
            let mut ln = 0usize;
            crate::push_bytes(&mut text, &mut ln, b"FRAMES ");
            crate::push_i32(&mut text, &mut ln, frames() as i32);
            crate::push_bytes(&mut text, &mut ln, b"  TIME ");
            crate::push_i32(&mut text, &mut ln, (sim_ticks() / 60) as i32);
            crate::push_bytes(&mut text, &mut ln, b"S");
            let line = unsafe { core::str::from_utf8_unchecked(&text[..ln]) };
            crate::immediate_text(font, 48, line, grey);
            let mut ln = 0usize;
            crate::push_bytes(&mut text, &mut ln, b"INPUT ");
            crate::push_i32(&mut text, &mut ln, input_used() as i32);
            crate::push_bytes(&mut text, &mut ln, b" / ");
            crate::push_i32(&mut text, &mut ln, input_cap() as i32);
            crate::push_bytes(&mut text, &mut ln, b" BYTES");
            let line = unsafe { core::str::from_utf8_unchecked(&text[..ln]) };
            crate::immediate_text(font, 60, line, grey);
            if !disc_ok && msg.is_empty() {
                msg = "GAME DISC REMOVED";
            }
        }
        if !msg.is_empty() {
            crate::immediate_text(font, 84, msg, amber);
        }
        let mut i = 0;
        while i < rows {
            let y = 112 + i as i16 * 22;
            if i == sel {
                rect_now(54, y - 3, 212, 14, 0x40, 0x70, 0xE0);
            }
            crate::immediate_text(font, y, labels[i], if i == sel { white } else { grey });
            i += 1;
        }
        crate::immediate_text(font, 208, "UP/DOWN: SELECT   X: CHOOSE   O: BACK", white);
        draw_brightness_now();
        gpu::draw_sync();
        fb.swap();
    }
}

fn outcome_toast(o: save::Outcome) {
    result_toast(match o {
        save::Outcome::DemoSaved => "DEMO SAVED",
        save::Outcome::Full => "MEMORY CARD FULL",
        save::Outcome::NoCard | save::Outcome::Removed => "CARD REMOVED - DEMO NOT SAVED",
        _ => "DEMO SAVE FAILED",
    });
}

/// The STOP RECORDING / DEMO BUFFER FULL screen. Returns true to resume
/// recording (only when `full` is false and the game disc is present), false
/// once the take was saved or discarded.
#[inline(never)]
#[optimize(size)]
pub(crate) fn stop_screen(full: bool, fb: &mut screen::Screen, font: &FontAtlas) -> bool {
    let i = rec_choice(if full { 1 } else { 0 }, fb, font);
    if !full && i == 0 {
        return true;
    }
    let save = if full { i == 0 } else { i == 1 };
    if save {
        outcome_toast(save_recording_behind_screen(fb, font));
    } else {
        cancel_recording();
        result_toast("DEMO DISCARDED");
    }
    false
}

/// Before SAVE WORLD / SAVE AND QUIT / LOAD WORLD while recording: ask the
/// player to save the demo first, discard it, or cancel the action. Returns
/// true when recording has ended and the card/world action may proceed.
#[inline(never)]
#[optimize(size)]
pub(crate) fn end_recording_for_card_action(fb: &mut screen::Screen, font: &FontAtlas) -> bool {
    if !recording() {
        return true;
    }
    match rec_choice(2, fb, font) {
        0 => {
            outcome_toast(save_recording_behind_screen(fb, font));
            true
        }
        1 => {
            cancel_recording();
            result_toast("DEMO DISCARDED");
            true
        }
        _ => false,
    }
}

// ---- Title attract pool ----------------------------------------------------

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum AttractDemo {
    Card(u8),
    Cd(usize),
}

/// Last attract demo loaded (persists across quit-to-title so the next title
/// song cannot pick the very same demo). Card slots use ids 0x100.. and CD
/// indices 0.. so the two pools cannot collide; 0xFFFF_FFFF means none yet.
static mut LAST_ATTRACT: u32 = 0xFFFF_FFFF;
/// Persistent xorshift state for the attract picker. The old seed was
/// `frame * odd ^ vblank_count`, but frame and the 60 Hz vblank counter are
/// both clock-derived, so on real hardware the modulo landed in a short cycle
/// (playing the CD demos in order and then alternating between two forever).
/// Keep a real PRNG state instead; seed it once from the caller's entropy and
/// advance it once per pick so picks do not depend on frame pacing.
static mut ATTRACT_RNG: u32 = 0;

fn attract_id(d: AttractDemo) -> u32 {
    match d {
        AttractDemo::Cd(i) => i as u32,
        AttractDemo::Card(slot) => 0x100 + slot as u32,
    }
}

#[inline(never)]
#[optimize(size)]
fn note_attract(d: AttractDemo) {
    unsafe { LAST_ATTRACT = attract_id(d) };
}

/// Pick one demo at random when the title song ends: the pool is every valid
/// recorded demo on the memory card (checked now, not at boot) plus the CD
/// `DEMO<n>.VXD` files when the game disc is in the drive. The demo played
/// last is excluded when another choice exists. Returns None when there is no
/// playable demo.
#[inline(never)]
#[optimize(size)]
fn attract_rand(seed: u32) -> u32 {
    unsafe {
        let mut s = ATTRACT_RNG;
        if s == 0 {
            s = seed ^ 0x9E37_79B9;
            if s == 0 {
                s = 0x1234_5678;
            }
        }
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        if s == 0 {
            s = 0x1234_5678;
        }
        ATTRACT_RNG = s;
        s
    }
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn pick_title_attract(seed: u32) -> Option<AttractDemo> {
    let disc = music::disc_is_game();
    let cd_count = if disc {
        music::cd_demo_count()
    } else {
        0
    };
    // Demo playback needs the game disc (layout tables live there); only
    // include the card demos when it is in the drive.
    let card = save::demos();
    let mut card_count = 0usize;
    let mut i = 0;
    if disc {
        while i < card.count {
            if card.entries[i].valid {
                card_count += 1;
            }
            i += 1;
        }
    }
    let total = cd_count + card_count;
    if total == 0 {
        return None;
    }
    let last = unsafe { LAST_ATTRACT };
    // Find the last demo's index in the current pool, if still present.
    let mut skip = usize::MAX;
    if total > 1 {
        let mut idx = 0usize;
        let mut c = 0usize;
        while c < cd_count {
            if c as u32 == last {
                skip = idx;
            }
            idx += 1;
            c += 1;
        }
        i = 0;
        while i < card.count {
            if card.entries[i].valid {
                if 0x100 + card.entries[i].slot as u32 == last {
                    skip = idx;
                }
                idx += 1;
            }
            i += 1;
        }
    }
    let pool = if skip != usize::MAX { total - 1 } else { total };
    let mut pick = (attract_rand(seed) as usize) % pool;
    if skip != usize::MAX && pick >= skip {
        pick += 1;
    }
    if pick < cd_count {
        return Some(AttractDemo::Cd(pick));
    }
    pick -= cd_count;
    i = 0;
    while i < card.count {
        if card.entries[i].valid {
            if pick == 0 {
                return Some(AttractDemo::Card(card.entries[i].slot));
            }
            pick -= 1;
        }
        i += 1;
    }
    None
}

// ---- Card / CD demo loading ------------------------------------------------

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum LoadFailure {
    NoCard,
    BadDemo,
    DiscRemoved,
}

#[inline(never)]
#[optimize(size)]
fn finish_demo_load(
    len: usize,
    kind: loading::Kind,
    source_cd: bool,
    expected_slot: Option<u8>,
    player: &mut Player,
    day: &mut u32,
    fb: &mut screen::Screen,
    font: &FontAtlas,
) -> Result<(), LoadFailure> {
    let buf = save::card_buf();
    let Some(h) = demo::parse_file(&buf[..len]) else {
        return Err(LoadFailure::BadDemo);
    };
    if let Some(slot) = expected_slot {
        if h.slot != slot {
            return Err(LoadFailure::BadDemo);
        }
    }
    let snap_at = HEADER_LEN + h.input_len as usize + h.sim_len as usize + h.audio_len as usize;
    let snap_end = snap_at + h.snapshot_len as usize;
    if snap_end != len || !save::payload_valid(&buf[snap_at..snap_end]) {
        return Err(LoadFailure::BadDemo);
    }
    if !music::disc_is_game() {
        return Err(LoadFailure::DiscRemoved);
    }
    match crate::layout::load_from_disc(h.layout) {
        crate::layout::LoadLayout::Ok => {}
        crate::layout::LoadLayout::DiscMissing => return Err(LoadFailure::DiscRemoved),
        crate::layout::LoadLayout::Bad => {
            crate::layout::reset();
            return Err(LoadFailure::BadDemo);
        }
    }
    if restore_snapshot(player, day, fb, font, &buf[snap_at..snap_end], kind).is_err() {
        crate::layout::reset();
        return Err(LoadFailure::BadDemo);
    }
    apply_cheats(player, h.flags);
    start_playback(h, source_cd);
    music::enter_world();
    Ok(())
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn load_card_demo(
    slot: u8,
    player: &mut Player,
    day: &mut u32,
    fb: &mut screen::Screen,
    font: &FontAtlas,
) -> Result<(), LoadFailure> {
    if !music::disc_is_game() {
        return Err(LoadFailure::DiscRemoved);
    }
    settle_gpu();
    music::park_for_disc_read();
    loading::set_kind(loading::Kind::Load);
    present_loading(fb, font, 0, 1);
    let name = save::demo_name(slot);
    let buf = save::card_buf();
    let len = match save::card().read(save::demo_name_str(&name), buf) {
        Ok(n) => n.min(buf.len()),
        Err(psx_mc::Error::NoCard) => return Err(LoadFailure::NoCard),
        Err(_) => return Err(LoadFailure::BadDemo),
    };
    let r = finish_demo_load(len, loading::Kind::Load, false, Some(slot), player, day, fb, font);
    if r.is_ok() {
        note_attract(AttractDemo::Card(slot));
    }
    r
}

#[inline(never)]
#[optimize(size)]
pub(crate) fn load_cd_demo(
    index: usize,
    player: &mut Player,
    day: &mut u32,
    fb: &mut screen::Screen,
    font: &FontAtlas,
) -> Result<(), LoadFailure> {
    let Some((lba, size)) = music::cd_demo_extent(index) else {
        return Err(LoadFailure::BadDemo);
    };
    let size = size as usize;
    let buf = save::card_buf();
    if size == 0 || size > buf.len() {
        return Err(LoadFailure::BadDemo);
    }
    settle_gpu();
    music::park_for_disc_read();
    loading::set_kind(loading::Kind::DemoCD);
    present_loading(fb, font, 0, 1);
    let mut reader = psx_pack::cd::SectorReader::with_cd(unsafe { psx_io::periph::Cd::steal() });
    if !reader.prepare() || !reader.start_read(lba) {
        let _ = reader.stop_proved();
        return Err(LoadFailure::DiscRemoved);
    }
    let mut sector = [0u32; psx_pack::cd::SECTOR_WORDS];
    let sectors = (size + 2047) / 2048;
    let mut s = 0usize;
    while s < sectors {
        if !reader.read_sector(&mut sector) {
            let _ = reader.stop_proved();
            return Err(LoadFailure::DiscRemoved);
        }
        let bytes = psx_io::iso::as_bytes(&sector);
        let at = s * 2048;
        let take = (size - at).min(2048);
        buf[at..at + take].copy_from_slice(&bytes[..take]);
        s += 1;
    }
    let _ = reader.stop_proved();
    let r = finish_demo_load(size, loading::Kind::DemoCD, true, None, player, day, fb, font);
    if r.is_ok() {
        note_attract(AttractDemo::Cd(index));
    }
    r
}

/// Draw the small in-world REC / DEMO label through the normal UI display
/// list (safe: it never alters simulation state).
pub(crate) fn draw_overlay(font: &FontAtlas) {
    if recording() {
        crate::ui_text(font, 286, 6, "REC", (0xFF, 0x60, 0x50));
    } else if playing() {
        crate::ui_text(font, 278, 6, "DEMO", (0xFF, 0xE0, 0x80));
    }
}
