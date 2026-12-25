//! PC VXDM v2 demo glue: recording/playback state over the shared `demo`
//! codec, card/CD demo discovery, frozen layout revisions, and the title
//! attract pool. The gameplay integration lives in `game.rs`.

use crate::demo::{
    self, AudioEvent, DecodeStep, Decoder, Encoder, FrameState, Header, SimEncoder, AUDIO_REC,
    HEADER_LEN, MAX_BLOCKS,
};
use std::path::PathBuf;

const IDLE: u8 = 0;
const RECORDING: u8 = 1;
const PLAYING: u8 = 2;

pub const AUDIO_STOP: u8 = 0;
pub const AUDIO_PLAY: u8 = 1;

/// One decoded/recorded playback input frame plus edge state.
#[derive(Copy, Clone)]
pub struct PadFrame {
    pub buttons: u16,
    pub prev_buttons: u16,
    pub left: (i16, i16),
    pub right: (i16, i16),
    pub sim_n: u8,
}

impl PadFrame {
    pub const NEUTRAL: PadFrame = PadFrame {
        buttons: 0,
        prev_buttons: 0,
        left: (0, 0),
        right: (0, 0),
        sim_n: 0,
    };
    pub fn pressed(&self, bit: u16) -> bool {
        self.buttons & bit != 0 && self.prev_buttons & bit == 0
    }
    pub fn held(&self, bit: u16) -> bool {
        self.buttons & bit != 0
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AttractDemo {
    Card(u8),
    Cd(usize),
}

pub struct DemoRun {
    state: u8,
    input_cap: usize,
    chosen_blocks: u8,
    frame_count: u32,
    sim_ticks: u32,
    snapshot: Vec<u8>,
    visited: [u8; demo::VISITED_BYTES],
    enc: Encoder,
    sim_enc: SimEncoder,
    events: Vec<u8>,
    sim_buf: Vec<u8>,
    audio: Vec<u8>,
    profile_x: u8,
    profile_y: u8,
    profile_flags: u8,
    full: bool,
    last_dim: u8,
    last_cx: i32,
    last_cz: i32,
    world_name: [u8; demo::NAME_BYTES],
    cheat_flags: u16,

    play_events: Vec<u8>,
    play_sim: Vec<u8>,
    play_audio: Vec<u8>,
    play_audio_pos: usize,
    play_cd: bool,
    play_modal: bool,
    play_frame_no: u32,
    dec: Decoder,

    frame: PadFrame,
    has_frame: bool,
    real_prev_buttons: u16,
    real_stick_center: [i16; 4],
    real_stick_valid: bool,
    cancel_requested: bool,

    last_attract: u32,
    attract_rng: u32,
    pub notice: String,
    pub notice_t: u16,
}

impl DemoRun {
    pub fn new() -> Self {
        Self {
            state: IDLE,
            input_cap: 0,
            chosen_blocks: 1,
            frame_count: 0,
            sim_ticks: 0,
            snapshot: Vec::new(),
            visited: [0; demo::VISITED_BYTES],
            enc: Encoder::new(),
            sim_enc: SimEncoder::new(),
            events: Vec::new(),
            sim_buf: Vec::new(),
            audio: Vec::new(),
            profile_x: 100,
            profile_y: 100,
            profile_flags: 0,
            full: false,
            last_dim: 0xFF,
            last_cx: i32::MAX,
            last_cz: i32::MAX,
            world_name: [b' '; demo::NAME_BYTES],
            cheat_flags: 0,
            play_events: Vec::new(),
            play_sim: Vec::new(),
            play_audio: Vec::new(),
            play_audio_pos: 0,
            play_cd: false,
            play_modal: false,
            play_frame_no: 0,
            dec: Decoder::new(0, 0),
            frame: PadFrame::NEUTRAL,
            has_frame: false,
            real_prev_buttons: 0,
            real_stick_center: [0; 4],
            real_stick_valid: false,
            cancel_requested: false,
            last_attract: 0xFFFF_FFFF,
            attract_rng: 0,
            notice: String::new(),
            notice_t: 0,
        }
    }

    pub fn reset(&mut self) {
        self.reset_session();
    }

    pub fn reset_session(&mut self) {
        crate::layout::reset();
        self.state = IDLE;
        self.input_cap = 0;
        self.chosen_blocks = 1;
        self.frame_count = 0;
        self.sim_ticks = 0;
        self.snapshot.clear();
        self.visited = [0; demo::VISITED_BYTES];
        self.enc = Encoder::new();
        self.sim_enc = SimEncoder::new();
        self.events.clear();
        self.sim_buf.clear();
        self.audio.clear();
        self.profile_x = 100;
        self.profile_y = 100;
        self.profile_flags = 0;
        self.full = false;
        self.last_dim = 0xFF;
        self.last_cx = i32::MAX;
        self.last_cz = i32::MAX;
        self.world_name = [b' '; demo::NAME_BYTES];
        self.cheat_flags = 0;
        self.play_events.clear();
        self.play_sim.clear();
        self.play_audio.clear();
        self.play_audio_pos = 0;
        self.play_cd = false;
        self.play_modal = false;
        self.play_frame_no = 0;
        self.dec = Decoder::new(0, 0);
        self.frame = PadFrame::NEUTRAL;
        self.has_frame = false;
        self.real_prev_buttons = 0;
        self.real_stick_center = [0; 4];
        self.real_stick_valid = false;
        self.cancel_requested = false;
    }

    pub fn recording(&self) -> bool {
        self.state == RECORDING
    }
    pub fn playing(&self) -> bool {
        self.state == PLAYING
    }
    pub fn input_semantic(&self) -> bool {
        self.state != IDLE
    }
    pub fn look_speed_x(&self) -> i32 {
        self.profile_x as i32
    }
    pub fn look_speed_y(&self) -> i32 {
        self.profile_y as i32
    }
    pub fn invert_y(&self) -> bool {
        self.profile_flags & demo::PROFILE_INVERT_Y != 0
    }
    pub fn sprint_toggle(&self) -> bool {
        self.profile_flags & demo::PROFILE_SPRINT_TOGGLE != 0
    }
    pub fn sneak_toggle(&self) -> bool {
        self.profile_flags & demo::PROFILE_SNEAK_TOGGLE != 0
    }
    pub fn bobbing(&self) -> bool {
        self.profile_flags & demo::PROFILE_BOBBING != 0
    }
    pub fn raw_axes(&self) -> bool {
        self.profile_flags & demo::PROFILE_RAW_AXES != 0
    }
    pub fn modal_frames(&self) -> bool {
        self.play_modal
    }
    pub fn input_used(&self) -> usize {
        if self.recording() {
            self.enc.len + self.sim_buf.len()
        } else {
            0
        }
    }
    pub fn input_cap(&self) -> usize {
        self.input_cap
    }
    pub fn input_near_full(&self) -> bool {
        self.recording() && self.input_cap.saturating_sub(self.input_used()) < 16
    }
    pub fn full(&self) -> bool {
        self.full
    }
    pub fn frames(&self) -> u32 {
        self.frame_count
    }
    pub fn sim_ticks(&self) -> u32 {
        self.sim_ticks
    }
    pub fn chosen_blocks(&self) -> u8 {
        self.chosen_blocks
    }
    pub fn playback_cd(&self) -> bool {
        self.play_cd
    }
    pub fn playback_frame_no(&self) -> u32 {
        self.play_frame_no
    }
    pub fn cur(&self) -> PadFrame {
        self.frame
    }
    pub fn has_frame(&self) -> bool {
        self.has_frame
    }
    pub fn cheat_flags(&self) -> u16 {
        self.cheat_flags
    }
    pub fn snapshot(&self) -> &[u8] {
        &self.snapshot
    }

    pub fn set_notice(&mut self, msg: &str) {
        self.notice = msg.to_string();
        self.notice_t = 180;
    }

    pub fn tick_notice(&mut self) {
        if self.notice_t > 0 {
            self.notice_t -= 1;
            if self.notice_t == 0 {
                self.notice.clear();
            }
        }
    }

    // ---- Recording ---------------------------------------------------------

    /// Start recording with the full VOXS snapshot. Mirrors PS1 begin_recording.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_recording(
        &mut self,
        snapshot: Vec<u8>,
        blocks: u8,
        cheats: u16,
        look_x: u8,
        look_y: u8,
        profile_flags: u8,
        world_name: [u8; demo::NAME_BYTES],
    ) -> bool {
        if self.playing() || blocks == 0 || blocks as usize > MAX_BLOCKS {
            return false;
        }
        let Some(cap) = demo::input_cap(blocks as usize, snapshot.len()) else {
            return false;
        };
        let total = HEADER_LEN + cap + demo::AUDIO_CAP + snapshot.len();
        if total > demo::payload_capacity(blocks as usize) {
            return false;
        }
        self.state = RECORDING;
        self.input_cap = cap;
        self.chosen_blocks = blocks;
        self.frame_count = 0;
        self.sim_ticks = 0;
        self.snapshot = snapshot;
        self.visited = [0; demo::VISITED_BYTES];
        self.enc = Encoder::new();
        self.sim_enc = SimEncoder::new();
        self.events = vec![0u8; cap];
        self.sim_buf.clear();
        self.audio.clear();
        self.profile_x = look_x.clamp(25, 200);
        self.profile_y = look_y.clamp(25, 200);
        self.profile_flags = profile_flags;
        self.full = false;
        self.last_dim = 0xFF;
        self.last_cx = i32::MAX;
        self.last_cz = i32::MAX;
        self.world_name = world_name;
        self.cheat_flags = cheats & demo::FLAG_CHEAT_MASK;
        self.frame = PadFrame::NEUTRAL;
        self.has_frame = false;
        true
    }

    /// Encode one recorded gameplay frame and make it the live input frame.
    pub fn set_live_frame(&mut self, st: FrameState) -> bool {
        if self.recording() && !self.full && !self.record_frame(st) {
            self.full = true;
            return false;
        }
        let prev = self.frame.buttons;
        let (l, r) = if self.raw_axes() {
            st.raw_axis_vectors()
        } else {
            st.stick_vectors()
        };
        self.frame = PadFrame {
            buttons: st.buttons,
            prev_buttons: prev,
            left: l,
            right: r,
            sim_n: st.sim_n,
        };
        self.has_frame = true;
        true
    }

    pub fn note_position(&mut self, x: i32, z: i32, dim: u8) {
        if !self.recording() {
            return;
        }
        let cx = crate::world_to_block_x(x) >> 4;
        let cz = crate::world_to_block_z(z) >> 4;
        if dim == self.last_dim && cx == self.last_cx && cz == self.last_cz {
            return;
        }
        self.last_dim = dim;
        self.last_cx = cx;
        self.last_cz = cz;
        demo::mark_ring(&mut self.visited, dim, cx, cz);
    }

    fn record_frame(&mut self, state: FrameState) -> bool {
        let enc_need = self.enc.bytes_needed(state);
        let mut next_sim = self.sim_enc;
        let mut run_buf = [0u8; 6];
        let sim_add = match next_sim.push(state.sim_n) {
            Some((value, run)) => demo::encode_sim_run(value, run, &mut run_buf),
            None => 0,
        };
        let total = self.enc.len + self.sim_buf.len() + enc_need;
        let sim_total = self.sim_buf.len() + sim_add;
        if total > self.input_cap || total - self.sim_buf.len() + sim_total > self.input_cap {
            return false;
        }
        let cap = self.input_cap;
        if !self.enc.push(&mut self.events[..cap], state) {
            return false;
        }
        if sim_add != 0 {
            self.sim_buf.extend_from_slice(&run_buf[..sim_add]);
        }
        self.sim_enc = next_sim;
        self.frame_count = self.frame_count.wrapping_add(1);
        self.sim_ticks = self.sim_ticks.wrapping_add(state.sim_n as u32);
        true
    }

    pub fn record_audio(&mut self, frame: u32, cmd: u8, a: u8, b: u8) -> bool {
        if !self.recording() || self.audio.len() + AUDIO_REC > demo::AUDIO_CAP {
            return false;
        }
        let e = AudioEvent { frame, cmd, a, b };
        let mut buf = [0u8; AUDIO_REC];
        if !demo::encode_audio(&e, &mut buf) {
            return false;
        }
        self.audio.extend_from_slice(&buf);
        true
    }

    pub fn cancel_recording(&mut self) {
        self.reset_session();
    }

    /// Finish the input streams, prune the snapshot to visited chunks and
    /// assemble one sealed VXDM file. Recording ends on success.
    pub fn assemble_recording(&mut self) -> Option<Vec<u8>> {
        if !self.recording() {
            return None;
        }
        let mut sim_buf = std::mem::take(&mut self.sim_buf);
        if let Some((value, run)) = self.sim_enc.finish() {
            let mut run_buf = [0u8; 6];
            let n = demo::encode_sim_run(value, run, &mut run_buf);
            if self.enc.len + sim_buf.len() + n > self.input_cap {
                return None;
            }
            sim_buf.extend_from_slice(&run_buf[..n]);
        }
        let event_len = self.enc.len;
        let sim_len = sim_buf.len();
        let input_len = event_len + sim_len;
        if input_len > self.input_cap {
            return None;
        }
        let audio_len = self.audio.len();
        let blocks = self.chosen_blocks as usize;
        if HEADER_LEN + input_len + audio_len + self.snapshot.len()
            > demo::payload_capacity(blocks)
        {
            return None;
        }
        // Prune the snapshot to visited chunks.
        let mut pruned = self.snapshot.clone();
        let visited = self.visited;
        let full_snap = pruned.len();
        let pruned_len = crate::save::prune_payload_in_place(&mut pruned, |dim, cx, cz| {
            demo::is_visited(&visited, dim, cx, cz)
        })
        .unwrap_or(full_snap);
        pruned.truncate(pruned_len.min(pruned.len()));
        let snap = pruned;
        let total = HEADER_LEN + input_len + audio_len + snap.len();
        if total > demo::payload_capacity(blocks) {
            return None;
        }
        let mut out = vec![0u8; total];
        let mut h = Header::EMPTY;
        h.flags = (if audio_len != 0 { demo::FLAG_AUDIO } else { 0 })
            | demo::FLAG_MODAL_FRAMES
            | self.cheat_flags;
        h.frame_count = self.frame_count;
        h.sim_ticks = self.sim_ticks;
        h.input_len = event_len as u16;
        h.sim_len = sim_len as u16;
        h.audio_len = audio_len as u16;
        h.snapshot_len = snap.len() as u32;
        h.world_name = self.world_name;
        h.slot = 0;
        h.look_speed_x = self.profile_x;
        h.look_speed_y = self.profile_y;
        h.profile_flags = self.profile_flags;
        h.layout = crate::layout::current_id();
        let mut hdr = [0u8; HEADER_LEN];
        demo::write_header(&mut hdr, &h);
        out[..HEADER_LEN].copy_from_slice(&hdr);
        let mut at = HEADER_LEN;
        out[at..at + event_len].copy_from_slice(&self.events[..event_len]);
        at += event_len;
        out[at..at + sim_len].copy_from_slice(&sim_buf);
        at += sim_len;
        out[at..at + audio_len].copy_from_slice(&self.audio);
        at += audio_len;
        out[at..at + snap.len()].copy_from_slice(&snap);
        if !demo::seal(&mut out, total) {
            return None;
        }
        self.sim_buf = sim_buf;
        self.state = IDLE;
        self.input_cap = 0;
        self.events.clear();
        self.frame = PadFrame::NEUTRAL;
        self.has_frame = false;
        Some(out)
    }

    // ---- Playback ----------------------------------------------------------

    /// Begin replaying a validated VXDM file. `events/sim/audio` are copied out
    /// of the file body so the caller can drop the file.
    pub fn start_playback(&mut self, file: &[u8], h: &Header, source_cd: bool) -> bool {
        let input_len = h.input_len as usize;
        let sim_len = h.sim_len as usize;
        let audio_len = h.audio_len as usize;
        let body = &file[HEADER_LEN..];
        if body.len() < input_len + sim_len + audio_len {
            return false;
        }
        self.play_events = body[..input_len].to_vec();
        self.play_sim = body[input_len..input_len + sim_len].to_vec();
        self.play_audio = body[input_len + sim_len..input_len + sim_len + audio_len].to_vec();
        self.play_audio_pos = 0;
        self.play_cd = source_cd;
        self.play_modal = h.flags & demo::FLAG_MODAL_FRAMES != 0;
        self.play_frame_no = 0;
        self.dec = Decoder::new_mode(
            h.frame_count,
            h.sim_ticks,
            h.profile_flags & demo::PROFILE_RAW_AXES != 0,
        );
        self.profile_x = h.look_speed_x;
        self.profile_y = h.look_speed_y;
        self.profile_flags = h.profile_flags;
        self.cheat_flags = h.flags & demo::FLAG_CHEAT_MASK;
        self.frame = PadFrame::NEUTRAL;
        self.has_frame = false;
        self.cancel_requested = false;
        self.state = PLAYING;
        true
    }

    /// Decode the next frame of the active demo. Returns None at end/error.
    pub fn next_playback_frame(&mut self) -> Option<PadFrame> {
        if !self.playing() {
            return None;
        }
        let prev = self.frame.buttons;
        let st = match self.dec.next_frame(&self.play_events, &self.play_sim) {
            DecodeStep::Frame(st) => st,
            DecodeStep::End | DecodeStep::Error => return None,
        };
        let (l, r) = if self.raw_axes() {
            st.raw_axis_vectors()
        } else {
            st.stick_vectors()
        };
        self.frame = PadFrame {
            buttons: st.buttons,
            prev_buttons: prev,
            left: l,
            right: r,
            sim_n: st.sim_n,
        };
        self.has_frame = true;
        self.play_frame_no = self.play_frame_no.wrapping_add(1);
        Some(self.frame)
    }

    /// End-of-tick edge latch: only the first sub-tick of a recorded frame
    /// sees freshly pressed buttons (PS1 edge semantics).
    pub fn end_tick(&mut self) {
        if self.has_frame {
            self.frame.prev_buttons = self.frame.buttons;
        }
    }

    /// Consume recorded jukebox commands up to `frame`.
    pub fn audio_events_at(&mut self, frame: u32) -> Vec<AudioEvent> {
        let mut out = Vec::new();
        if !self.playing() || self.play_audio.len() % AUDIO_REC != 0 {
            return out;
        }
        while self.play_audio_pos + AUDIO_REC <= self.play_audio.len() {
            let at = self.play_audio_pos;
            let Some(e) = demo::decode_audio(&self.play_audio[at..at + AUDIO_REC]) else {
                break;
            };
            if e.frame > frame {
                break;
            }
            out.push(e);
            self.play_audio_pos += AUDIO_REC;
        }
        out
    }

    // ---- Real-input cancel / calibration ----------------------------------

    pub fn reset_real_input(&mut self, center: [i16; 4], valid: bool) {
        self.real_prev_buttons = 0;
        self.real_stick_center = center;
        self.real_stick_valid = valid;
        self.cancel_requested = false;
    }

    pub fn note_real_event(&mut self) {
        if self.playing() {
            self.cancel_requested = true;
        }
    }

    pub fn take_cancel_requested(&mut self) -> bool {
        let c = self.cancel_requested;
        self.cancel_requested = false;
        c
    }

    pub fn real_input(&mut self, buttons: u16, sticks: Option<[i16; 4]>) -> bool {
        if buttons & !self.real_prev_buttons != 0 {
            self.real_prev_buttons = buttons;
            return true;
        }
        self.real_prev_buttons = buttons;
        if let Some(s) = sticks {
            if !self.real_stick_valid {
                self.real_stick_center = s;
                self.real_stick_valid = true;
                return false;
            }
            let c = self.real_stick_center;
            let moved = |v: i16, centre: i16| (v as i32 - centre as i32).abs() > 60;
            if moved(s[0], c[0])
                || moved(s[1], c[1])
                || moved(s[2], c[2])
                || moved(s[3], c[3])
            {
                return true;
            }
        }
        false
    }

    // ---- CD demo discovery & attract pool ---------------------------------

    /// Names `DEMO<n>.VXD` discovered in `assets/demos`, sorted by `n` (1-based
    /// PS1 CD demo indices 1..8 but exposed as 0-based positions).
    pub fn cd_demo_paths() -> Vec<PathBuf> {
        let Some(assets) = crate::audio::find_assets_dir() else {
            return Vec::new();
        };
        let dir = assets.join("demos");
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut items: Vec<(u32, PathBuf)> = Vec::new();
        for ent in rd.flatten() {
            let name = ent.file_name();
            let name = name.to_string_lossy().to_ascii_uppercase();
            if let Some(rest) = name.strip_prefix("DEMO") {
                if let Some(num) = rest.strip_suffix(".VXD") {
                    if let Ok(n) = num.parse::<u32>() {
                        items.push((n, ent.path()));
                    }
                }
            }
        }
        items.sort_by_key(|(n, _)| *n);
        items.into_iter().map(|(_, p)| p).collect()
    }

    pub fn cd_demo_count() -> usize {
        Self::cd_demo_paths().len()
    }

    /// True when the shared assets (the PC equivalent of the game disc) exist.
    pub fn disc_present() -> bool {
        crate::audio::find_assets_dir().is_some()
    }

    fn attract_id(d: AttractDemo) -> u32 {
        match d {
            AttractDemo::Cd(i) => i as u32,
            AttractDemo::Card(slot) => 0x100 + slot as u32,
        }
    }

    pub fn note_attract(&mut self, d: AttractDemo) {
        self.last_attract = Self::attract_id(d);
    }

    fn attract_rand(&mut self, seed: u32) -> u32 {
        let mut s = self.attract_rng;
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
        self.attract_rng = s;
        s
    }

    /// Pick one demo at random when the title song ends: valid card demos plus
    /// `assets/demos/DEMO<n>.VXD`. The last played demo is excluded when
    /// another choice exists.
    pub fn pick_title_attract(&mut self, seed: u32, card: &mut crate::card::CardFile) -> Option<AttractDemo> {
        if !Self::disc_present() {
            return None;
        }
        let cd_count = Self::cd_demo_count();
        let list = crate::save::demos(card);
        let mut card_slots: Vec<u8> = Vec::new();
        if list.card {
            for i in 0..list.count {
                if list.entries[i].valid {
                    card_slots.push(list.entries[i].slot);
                }
            }
        }
        let total = cd_count + card_slots.len();
        if total == 0 {
            return None;
        }
        let last = self.last_attract;
        let mut skip = usize::MAX;
        if total > 1 {
            let mut idx = 0usize;
            for c in 0..cd_count {
                if c as u32 == last {
                    skip = idx;
                }
                idx += 1;
            }
            for slot in &card_slots {
                if 0x100 + *slot as u32 == last {
                    skip = idx;
                }
                idx += 1;
            }
        }
        let pool = if skip != usize::MAX { total - 1 } else { total };
        let mut pick = (self.attract_rand(seed) as usize) % pool;
        if skip != usize::MAX && pick >= skip {
            pick += 1;
        }
        if pick < cd_count {
            return Some(AttractDemo::Cd(pick));
        }
        pick -= cd_count;
        card_slots.get(pick).copied().map(AttractDemo::Card)
    }

    /// Resolve a card or CD demo file and validate it, returning the file and
    /// header. Loads the demo's layout revision on success for the caller.
    pub fn load_demo_file(
        &mut self,
        choice: AttractDemo,
        card: &mut crate::card::CardFile,
    ) -> Result<(Vec<u8>, Header), &'static str> {
        let (file, source_cd) = match choice {
            AttractDemo::Card(slot) => (crate::save::read_demo(card, slot)?, false),
            AttractDemo::Cd(index) => {
                let paths = Self::cd_demo_paths();
                let path = paths.get(index).ok_or("BAD DEMO")?;
                let bytes = std::fs::read(path).map_err(|_| "BAD DEMO")?;
                (bytes, true)
            }
        };
        let Some(h) = demo::parse_file(&file) else {
            return Err("BAD DEMO");
        };
        let snap_at = HEADER_LEN
            + h.input_len as usize
            + h.sim_len as usize
            + h.audio_len as usize;
        let snap_end = snap_at + h.snapshot_len as usize;
        if snap_end != file.len() || !crate::save::payload_valid(&file[snap_at..snap_end]) {
            return Err("BAD DEMO");
        }
        if !Self::disc_present() {
            return Err("DEMO STOPPED: INSERT GAME DISC");
        }
        match crate::layout::load_from_assets(h.layout) {
            crate::layout::LoadLayout::Ok => {}
            crate::layout::LoadLayout::DiscMissing => {
                return Err("DEMO STOPPED: INSERT GAME DISC")
            }
            crate::layout::LoadLayout::Bad => {
                crate::layout::reset();
                return Err("BAD DEMO");
            }
        }
        let snap = &file[snap_at..snap_end];
        if !crate::save::payload_valid(snap) {
            crate::layout::reset();
            return Err("BAD DEMO");
        }
        if !self.start_playback(&file, &h, source_cd) {
            crate::layout::reset();
            return Err("BAD DEMO");
        }
        self.note_attract(choice);
        Ok((file, h))
    }
}

impl Default for DemoRun {
    fn default() -> Self {
        Self::new()
    }
}
