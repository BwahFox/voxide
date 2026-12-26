# Demo system — recording and attract playback (PS1)

Status: implemented in 0.9.0 and shipped in 0.9.1; the 1.0 attract pack
refreshed DEMO1..6 and DEMO8 to VOXS v25/layout revision 1 (DEMO7 Greenvale
remains the v24/layout 0 legacy recording). The format, guards, card writes,
pruning, CD attract path and host builder below are live; no new large static
buffer is used.

Implementation notes (0.9.0):

- `game/src/demo.rs` holds the pure core (VXDM v2 header/checksum, semantic
  direction/speed stick codec, packed event-RLE and separate sim-tick RLE
  codec, audio table, block budget, visited-chunk bitset), included by both PS1
  and host tools. Live non-demo gameplay still uses raw sticks; recording maps
  them through the current deadzones into the canonical codec and feeds the
  decoded result to gameplay *and* the stream, so replay cannot desync. The
  recording profile (look speeds, invert Y, sprint/sneak toggles, bobbing) is
  stored in the header; settings and difficulty rows are locked while recording
  and playback uses the recorded profile. Normal creative play stays on the
  live virtual catalogue and does not stock `INV`; recording a creative demo
  reloads the starting snapshot, materialises 64 of every creative-catalogue
  tab item into `INV`, sets VOXS flag bit 5 (`FLAG_CREATIVE_INV`) and
  re-serialises the snapshot so the demo carries the real inventory. A
  snapshot with flag bit 5 (including old creative demo snapshots that were
  stocked and marked) lists and uses its real saved inventory; normal saves
  without the bit load with virtual creative. When the take ends, the live
  session restores its pre-recording virtual-creative `INV`. Creative
  placement/crafting/container paths keep stacks unlimited in both modes. The
  CHEATS page (including GAME MODE) is locked while recording so the saved
  creative-inventory layout cannot change mid-take. `demo-convert`
  converts legacy VXDM v1 files or every demo on a card to v2 using exact
  signed deadzone-scaled axes (`PROFILE_RAW_AXES`), avoiding semantic-codec
  rounding drift on long v1 takes.
- `game/src/demo_run.rs` holds the PS1 glue (record/play state, snapshot
  restore over the shared loader, stop/block-budget screens, card/CD loaders,
  overlay). `game/src/save.rs` has the hidden demo names, `save::demos`,
  `plan_demo` staged writes, `serialize_into`/`load_payload` and
  `prune_payload_in_place`; `edits.rs` has in-place packed edit pruning.
- `tools/voxide-tools/src/bin/make-demo.rs` builds `DEMO*.VXD` from a packed
  VOXS snapshot and a PXITAPE1/PXITAPE2 tape (validating the snapshot and
  tape; `--god`, `--hide-hud`, `--fly` set the starting cheat header flags);
  `assets/demos/DEMO1.VXD`..`DEMO8.VXD` are the committed CD attract demos, one
  recorded take per original example world (Castle Town, Metropolis, Grand
  Cathedral, Sun Pyramid, Sky Citadel, Harbor Lighthouse, Greenvale Farm,
  Dwarven Deep Mine), packaged by `make pack` with `--file`.
  `tools/voxide-tools/src/bin/demo-convert.rs` converts v1 `.VXD` files or
  cards (`BESLES-00000VXDEMO*`) in place to v2.
- `TITLE_DEMO`/`TITLE_ATTRACT`/`TITLE_NOTICE` drive the title demo request,
  continuous attract loop and warning banner; `loading::Kind::DemoPrep/
  DemoSave/DemoCD` provide the loading text. The title's fifth button
  (`ATTRACT MODE`) starts continuous playback: a natural demo end resets the
  session and loads the next demo from the same pool directly, skipping the
  title until real pad input (or a load/disc failure) returns to it. Real-pad
  cancel uses buttons and stick axes measured from the pad's resting centre
  captured at demo start, with a 60-count deadzone (the top gameplay setting),
  so a worn/off-centre DualShock at rest does not cancel playback.
- Session cheats that are not in the VOXS snapshot (GOD MODE, HIDE HUD and
  player flight) are captured in the VXDM header flags when a recording
  starts, restarted at the clean reload and applied on both card and CD
  playback. Mode flags (creative, peaceful, flat, sky, time lock) already ride
  in the snapshot. The CHEATS page refuses state changes while recording (it
  would otherwise change simulation outside the input stream and desync
  playback); configure cheats before starting the recording.
- Frozen UI layout revisions: VXDM header byte 42 names a layout revision
  (`0..99`, old demos byte 0 = historical 0.9.0 tables). `game/src/layoutfile.rs`
  defines fixed 2672-byte `LAYOUT<n>.DAT` files holding the creative inventory
  tabs and item order (+ tab tiles/names), furnace list, and crafting recipe
  definitions/order/tabs/labels; `assets/layouts/LAYOUT<n>.txt` is the source
  for `LAYOUT<n>.DAT` (packed by `make pack`), and `convert-layout` + `make
  layout-check` generate/verify them. Revision 0 stays frozen for old demos;
  revision 1 is the current tables with boats, minecarts and rails. `game/src/layout.rs` compiles the current
  revision into the image for normal gameplay and new recordings; on playback
  it requires the game disc and loads only the demo's named revision from
  `LAYOUT<n>.DAT` into the idle `save::JOB` scratch (no extra large buffer),
  restoring the current revision when leaving the demo. Old revisions must be
  kept in `assets/layouts/` so future inventory/recipe layout changes never
  shift an old demo's grid or recipe positions. All card and CD demo playback
  now requires the game disc (removal stops playback with the reinsert warning;
  title attract excludes demos when the disc is absent).
- Title attract with MUSIC at 0%: a muted title pick waits out the chosen
  piece's nominal `length_ms` (converted to 60 Hz VBlanks) before firing the
  same consume-once title-song-end event; muting a playing title piece starts
  that timer for its remaining duration, and raising the volume while it is
  pending starts a real title piece. World volume-0 scheduling still uses the
  normal game delay immediately.
- The release build uses `opt-level = 2`; the shipping PGO link has 17,416 B
  free RAM and 7,336 B boot-overlay headroom in 1.0.0 (see `LIMITS.md`).
- Entity replay: mobs, arrows, item drops, particles, primed TNT, lightning,
  fire and crops/saplings are deterministic from the clean snapshot start.
  `reset_runtime_state` (main.rs) plus the module resets give recording start
  and playback one cold state: world/weather/fire/mob/TNT RNG seeds, weather
  lightning sub-step and rain probe, particle/drop/XP/tutorial/crafting/menu
  transients, blast run counters, redstone/bow state and the adaptive plant
  draw-distance scale/relax timer are reset identically.
  During recording and playback `slack` uses a fixed deterministic work budget
  per frame instead of wall-clock spare time (so TNT detonation, blasts and
  fire advance on the same frame in both passes), and chunk streaming uses a
  deterministic slice count (recording-pause frames do not stream), while blast
  finishing does not wait on edit-mesh timing. Live gameplay keeps its
  clock-aware throttling. Gate journey record/playback of a night zombie attack
  matched player health at every shared sim tick.

## Summary

A demo is a **deterministic replay of player input** from a saved starting world
snapshot. It is not a video, does not store frames or sound, and does not need
to stream from the CD during playback.

One demo is **one hidden memory-card file** (`BESLES-00000VXDEMO01..99`):

- a small header;
- the event-compressed input stream whose block budget is chosen at start;
- an optional tiny jukebox-command table;
- a normal `VOXS` world snapshot of the starting state, pruned at stop to only
  the chunks the demo actually loads/visits.

The snapshot is still loaded exactly like a normal saved world: it is parsed into
the player/`EDITS`/world statics through the existing save loader. During
recording, the full starting snapshot lives in the idle `save::JOB` card-job
scratch (not in `BUF`), so `BUF` is free for the input stream and no temporary
card file is needed. At stop, the snapshot is pruned in place to the visited
chunks, then input + audio + pruned snapshot are packed into one file in `BUF`
and written to the card once. Deleting a demo deletes one file and frees all its
blocks.

Keeping one file instead of a paired snapshot+input set saves a whole card
block's first-block overhead (and one directory entry) on every demo, which
matters on a 15-block card. Pruning means a demo started in a large edited world
(e.g. Castle Town's 23 KB save) still stores only the edit records for chunks it
actually loads.

CD demos use the same single-file format (`DEMO1.VXD..` in the game disc root)
and share the title-song-end random pool with valid recorded card demos; the
memory card is checked when the choice is made, and both pools require the game
disc to be inserted.

## Goals and constraints

Required behaviour:

- Record from the pause menu while the game disc is inserted.
- Store only the starting world state and compressed input; no card saves during
  demo playback.
- Demo playback is sandboxed: card writes/format/delete/save and all world/game
  exit paths are disabled inside a demo. Only a normal demo end or real-pad
  cancel returns to the title, without saving.
- While recording, pause/menu/card actions are never captured into the input
  stream. The player can still write to the card during recording, but doing so
  either suspends the recording (e.g. SAVE SETTINGS) or ends it first (SAVE
  WORLD / SAVE AND QUIT TO TITLE / LOAD WORLD), with the buffered take saved or
  discarded explicitly.
- Let the player choose how many memory-card data blocks ("slots") one demo
  recording may use at start, so longer demos can be recorded; one block is the
  default/minimum and the saved file uses only the blocks it actually needs.
- Store only the snapshot edits for chunks the demo loads/visits (e.g. Castle
  Town's 23 KB save prunes to a small snapshot rather than carrying the whole
  world), shrinking the final file/card footprint.
- Compress input well enough that a 2-minute demo fits reasonably even in the
  default one-block budget.
- Keep demos hidden from the normal WORLDS menu; `Triangle` on WORLDS opens the
  player-recorded demo list, including delete.
- Card demo loading uses the normal memory-card loading text:
  `Loading world from Memory Card Slot 1...`
- CD demos from example worlds are playable at random after the title song ends;
  after the demo ends, return to the title.
- CD demo loading says `Loading world from CD...` and warns
  `Do not remove the CD from the drive!`.
- Removing the game disc during any demo load or playback immediately returns
  to the title with a warning, and all demo playback (card and CD) requires the
  game disc to load the demo's frozen layout revision.
- If the game disc is removed while recording, pause with a warning and offer to
  stop/save or delete leftover/partial demo data.
- Jukebox is allowed during recording only for built-in game music; audio CDs
  are blocked while recording.
- Do not add disc reads during gameplay; all CD demo data is read before the
  demo loop starts.

Engineering constraints:

- PS1 is `no_std`, fixed statics, and only 9,560 B free in the 0.8.1 shipping
  link. Do not add a second 8 KiB buffer; reuse `save::BUF` (`32,560 B`).
- `save::BUF` is free during gameplay whenever `save::busy()` is false. Demo
  recording and playback must be mutually exclusive with card save/load jobs.
- The current save snapshot (`VOXS` v24) already serializes the player,
  inventory, hotbar, equipment, chests, furnaces, signs, weather, day, flags,
  edited blocks, seed and tamed wolves. Reuse it instead of inventing a second
  world format.

## Why input replay from a clean start

Recording live input at frame boundaries and replaying it only works if the
simulation starts from the same state in both passes. The current loop already
has the pieces needed:

- The pad is polled once per rendered frame and the same stick/button state is
  applied to all `sim_n` fixed 60 Hz sub-ticks of that frame.
- Edge actions (`pressed_since`) fire on the first sub-tick only.
- Many gameplay decisions, particle/drop randomness and interaction rolls use
  the loop's `frame` counter, while world clocks use `SIM_TICK` and `day`.
- Wild mobs, drops, particles, primed TNT, fire/blast queues and mob RNG are not
  part of the `VOXS` save.

Therefore **starting a recording first cleans the world**:

1. Serialize the current persistent state to a `VOXS` snapshot in `BUF`.
2. Reload/restore that snapshot into a cold simulation state, using the same
   routine playback will use:
   - `world::reload` the ring from the snapshot seed and edits;
   - restore player, inventory, containers, signs, weather, day, mode flags and
     wolves from the snapshot;
   - clear transient entities and reset session state/RNGs
     (`mob::reset_session`, `tnt::reset_session`, `world::reset_session`,
     `weather::reset`/restore, `clear_world_entities`, `torch_forget`,
     `redstone::reset`, `sleep::cancel`, `bow::reset`, `reset_runtime_state`
     for particles/drops/XP/tutorial/crafting timers and `world_rand`);
   - set local `frame = 0` and `SIM_TICK = 0`.
3. Start recording from that state.

This means recording begins with a brief reload (behind a small
`PREPARING DEMO` loading screen) and does not carry in-flight arrows, dropped
items, particles, TNT or wild mobs into the demo. That is a deliberate, honest
trade-off: the demo starts from the same clean world a save/load would produce,
and recording and playback cannot diverge at frame zero. Entities that appear
during the take (wild mobs, skeletons' arrows, mob loot, particles, primed TNT,
lightning and fire) are simulated deterministically from that clean seed, so a
mob fight or explosion replays exactly; recording/playback also use the fixed
demo slack budget and deterministic streaming described above so wall-clock
frame pacing cannot shift TNT, fire, blasts or chunk residency between passes.

For the same reason, record `sim_n` per frame and replay that value directly.
Every recorded frame still advances exactly its recorded `sim_n` sub-ticks and
increments `frame` once; the simulation never catches up on wall-clock time.
To keep a 60 Hz take real-time on a console whose render frame is slower than
one VBlank, playback runs a VBlank-paced display clock: when the recorded tick
clock is behind the elapsed VBlanks, that recorded frame skips rendering (but
still steps its input, simulation, actions and deterministic streaming budget,
and increments `frame`), so the next due frame is shown. When the recorded
frame carries `sim_n > 1` and is ahead of the VBlank clock, the previous
picture is held until it is due. The simulation state therefore remains
identical to a full render-every-frame playback while the take keeps its
recorded duration on both PC and PS1; the presenter is capped to 60 Hz during
demo playback so a fast frame does not race.

## Input stream

### Per-frame state

Capture and replay this state for every gameplay frame:

| Field | Size | Notes |
| --- | ---: | --- |
| `buttons` | `u16` | `ButtonState::bits()` |
| left stick | 2 bytes (`dir`, `speed`) | semantic stick state: direction sector `0..255`, speed `0..127` |
| right stick | 2 bytes (`dir`, `speed`) | same semantic encoding |
| `sim_n` | 1 byte per run | fixed 60 Hz sub-ticks this frame advanced (typically 1..=3; 0 for modal UI frames); RLE-compressed separately |

**Stick encoding:** while recording, raw centred sticks are passed through the
current radial deadzone with the game's scaled response (`scale_stick`, exactly
matching `psx_pad::Deadzone::scaled`). A zero result is neutral `(0, 0)`;
otherwise speed is the larger axis magnitude (`1..=127`) and direction is the
nearest of 256 angle sectors (`1/256` turn each, computed with an integer
octant atan table). Playback reconstructs the deadzone-scaled vector from
`DIRS[dir] * speed / 127`. Recording feeds that decoded vector to gameplay and
playback feeds the same vector, so the two passes cannot disagree; live
non-demo gameplay still uses raw sticks and its live settings untouched.
Because `update_player` skips the deadzone step for semantic demo input, the
stream is deterministic even if control settings differ at playback time.
Header profile fields (`look_speed_x/y`, `PROFILE_*` flags for invert Y,
toggle sprint, toggle sneak and view bobbing) carry the remaining
input-affecting settings; setting and difficulty rows are locked while
recording (`LOCKED WHILE RECORDING`) and playback uses the header profile.

Direction resolution is ~1.4 degrees and speed has 127 levels, so live
recordings have compact sticks without making the controls feel stepped. The
v1 `& 0xFC` raw quantization is gone; modal frames record neutral sticks and
`sim_n = 0`. Converted legacy v1 demos set profile flag bit 4
(`PROFILE_RAW_AXES`): their four stick bytes are exact signed deadzone-scaled
axes (`left_x, left_y, right_x, right_y` as i8) instead of `(dir, speed)`
pairs. `demo-convert` applies the deadzone once and stores those exact axes so
old long recordings do not accumulate semantic-rounding drift (Sun Pyramid
demo 2).

Buttons and sticks are recorded from the polled pad only for frames that are
part of the demo. Pause/recording-pause frames are not captured and must not
advance `frame` or consume a catch-up burst from the game clock while open.
Recording and playback both baseline their button edge state on the first
frame's held buttons and reset the held-jump delay, so a confirm button still
held from the start prompt (Space/Cross) is not captured as a jump at frame 0.

### Event/RLE encoding

Raw per-frame input would cap a one-block stream at roughly 44 s at 30 fps.
Use change events for buttons and semantic sticks, with a separate sim-tick
run stream:

- Event state: previous buttons and four stick bytes (initially `0`, neutral).
- For each recorded frame:
  - if buttons and sticks equal the previous state, increment `skip`;
  - otherwise emit one `u8 header`:
    - bits `0..4`: changed-field mask:
      - bit 0: `buttons` changed -> `u16` new value XOR previous (LE);
      - bit 1: `left_dir`, bit 2: `left_speed`, bit 3: `right_dir`,
        bit 4: `right_speed` -> `u8` each (absolute; speed must be `0..=127`,
        and speed 0 requires dir 0);
    - bits `5..7`: `skip` when `0..=6`; `7` is an escape followed by the skip
      as an unsigned LEB128 varint. A no-op event, an escaped skip `< 7`,
      unknown mask bits, malformed varints, truncation and skips past
      `frame_count` are rejected.
- `sim_n` is a separate run-length stream: each run is `value: u8` followed by
  LEB128 of `run_len - 1`. Runs are decoded one value per emitted frame and
  must cover exactly `frame_count` frames with no trailing bytes. Moving
  `sim_n` out of the event stream means a frame-rate wobble (alternating
  1/2-tick frames) no longer forces an input event on every frame.
- `frame_count` and `sim_ticks` live in the header; the last event state holds
  through trailing frames. The decoder rejects any stream that would exceed
  `frame_count`, leave pending events/skips, or mismatch the tick total.

This makes holding a direction, standing still, or holding a button cost almost
nothing, and removes analog jitter inside the deadzone and around the canonical
direction/speed grid. Do not use a general purpose compressor: code size and
RAM matter more than a few bytes here.

When the input buffer nears or reaches its cap, stop recording cleanly and open
the recording-pause screen with `DEMO BUFFER FULL` and **SAVE** / **DISCARD**
choices. Never silently truncate a take.

### Jukebox command side-table

Jukebox UI is a modal loop and is not part of the input stream. While recording,
record only explicit jukebox operations as `(frame_index: u32, cmd: u8, a: u8,
b: u8)` events in a separate small table (cap e.g. 256 B, roughly 36 actions):

- `cmd 0`: stop
- `cmd 1`: play built-in soundtrack `a = track`, `b = mode (once/loop/all)`

During playback the normal loop sees the recorded L2-on-jukebox-block input; the
demo guard suppresses opening the jukebox UI and instead applies any queued
commands at that recorded frame. Built-in soundtrack pieces stream from the game
disc as usual. Audio-CD entries are hidden/refused while recording, and
`music::disc_state()` being anything other than `Game` during recording trips
the disc-removed recording pause. The side table is tiny and optional; if it
fills, stop recording or disable further jukebox changes while keeping the take.

## Demo file (v2)

### Card name

Use one hidden game file with the same 20-byte BIOS name shape as worlds:

- `BESLES-00000VXDEMO01` through `BESLES-00000VXDEMO99`
- file title: `VOXIDE DEMO`

The prefix differs from `VOXIDE01..99` (`VXDEMO` vs `VOXIDE`), so
`world_slot_of`/`worlds()` never list demos in WORLDS. Add `demo_slot_of` and
`is_game_file` beside the world helpers so card space accounting does not call
them other games' files; add a `demos` block count to `save::Space` (or fold it
into this game's files in the create-world space display). The console BIOS
memory-card manager shows it as an ordinary save file; that is a platform
feature, not a bug. Deleting a demo deletes its one file.

### Layout

All integers little-endian. Header, 44 bytes:

| Offset | Size | Field |
| ---: | ---: | --- |
| 0 | 4 | magic `VXDM` |
| 4 | 2 | format version `2` |
| 6 | 2 | flags (bit 0 = audio command table present, bit 1 = GOD MODE, bit 2 = HIDE HUD, bit 3 = flying, bit 4 = modal UI frames in the input stream) |
| 8 | 4 | `frame_count` |
| 12 | 4 | `sim_ticks` total |
| 16 | 2 | `input_len` (event-stream bytes) |
| 18 | 2 | `audio_len` |
| 20 | 4 | `snapshot_len` (pruned `VOXS` payload bytes) |
| 24 | 4 | checksum (FNV-1a over header with checksum zeroed + body) |
| 28 | 8 | world display name (for the demo list) |
| 36 | 1 | demo slot (`0..98`, also in the file name) |
| 37 | 1 | `look_speed_x` percent (25..=200) |
| 38 | 1 | `look_speed_y` percent (25..=200) |
| 39 | 1 | profile flags: bit 0 invert Y, bit 1 toggle sprint, bit 2 toggle sneak, bit 3 view bobbing, bit 4 raw signed axes (`PROFILE_RAW_AXES`, converted v1 demos) |
| 40 | 2 | `sim_len` (sim-tick RLE bytes) |
| 42 | 1 | frozen UI layout revision (`0..99`, `LAYOUT<n>.DAT`; old v2 demos have 0 = historical tables) |
| 43 | 1 | reserved (0) |

Body, in order:

1. `input_len` bytes of event stream;
2. `sim_len` bytes of sim-tick RLE stream;
3. `audio_len` bytes of 7-byte jukebox command records (present when flag bit 0);
4. `snapshot_len` bytes of a pruned standard `VOXS` payload (the starting world).

Total `44 + input_len + sim_len + audio_len + snapshot_len` must fit
`save::BUF` (`32,560 B`) and the chosen block budget. Use the exact card rule
(`psx_mc::blocks_for(16 + total)`, with the existing 16-byte container
allowance) when preflighting:

- `chosen_blocks` is in `1..=4` (see below; four blocks are the `BUF`/card
  practical ceiling for a single file that playback reads whole into `BUF`);
- `audio_len <= 256 B`;
- the file uses only the blocks its final length needs — the chosen allocation
  is a maximum budget, not zero-padded blocks.

The input header checksum covers the final compact header + input + sim + audio
+ snapshot.

Legacy v1 (40-byte header, four raw quantised stick axes, `sim_n` inline in
the event stream, reserved bytes 37..39) is not read by the game; use
`demo-convert` to rewrite existing `.VXD` files and every `VXDEMO` card file to
v2. The converter uses deadzone 60 for both sticks, the game defaults (v24 demo snapshots still replay through `legacy.rs` with the old count inventory and inventory-screen rules; v26 reads v25/v24 snapshots, so older v23 snapshots need a build that reads v23);
`--move-dz`/`--look-dz` override them for a recording made with other settings,
and writes exact signed deadzone-scaled axes with `PROFILE_RAW_AXES` so the
converted replay matches the v1 recording's integer gameplay input exactly.

### Snapshot handling (loaded like a normal world, pruned to visited chunks)

The snapshot is a standard `VOXS` payload of the starting state, created with
the existing `save::serialize` layout and loaded with the same parser as a normal
world save. No demo wrapper is needed around the snapshot.

During recording the full starting snapshot lives in the idle `save::JOB`
scratch (`46,288 B`), not in `BUF`:

- `save::JOB` is a `CardJob` that is only live while `save::busy()`. Demo
  recording and playback are mutually exclusive with save jobs; expose a
  `demo_snapshot_scratch()` byte slice over that storage (or a small union/helper
  in `save.rs`) that is valid only while no card job is active. A full save
  payload fits comfortably in it (normal save max is inside `BUF`, 32,560 B).
- At recording start, serialize the full snapshot into that scratch, compute
  `snapshot_len`, clean-reload the world from that payload through the normal
  load path, and leave the snapshot bytes untouched for stop-time pruning. `BUF`
  is then free for the input stream.
- Track visited chunks in a small static hash bitset (e.g. 256 B = 1024 bits
  keyed by hash of dimension + chunk `(cx, cz)`). Mark every chunk in the 5×5
  loaded ring at recording start and whenever the loaded ring changes or the
  dimension changes. Hash collisions only mark extra bits and keep extra edit
  records (safe); they never drop a needed record.
- At stop, prune the full snapshot in place in `JOB`: parse the `VOXS` header and
  non-edit sections (player/inventory/chests/furnaces/signs/weather/world), then
  walk the packed edit section and keep any record whose bounding box intersects
  a marked chunk; drop records entirely in unvisited chunks. Copy the kept
  packed records forward in place (destination <= source), update the header
  edit count and total payload length, and leave all non-edit sections
  unchanged. A record that spans a visited chunk is kept whole, so cross-chunk
  walls/lines/ribbons remain intact. Containers/signs are few and are kept whole
  for this format.
- Unvisited chunks regenerate from the seed exactly as they did during recording
  because they were never loaded/edited, so the pruned snapshot reproduces the
  same played experience while shrinking Castle Town's 23 KB save to roughly the
  chunks touched by the demo (typically a few hundred bytes to a few KB).
- If pruning is not possible for any reason, keep the full snapshot (still valid
  and already covered by the budget).

### Recording-size budget (memory-card blocks)

The block budget applies to the **single demo file** (header + input + audio +
pruned snapshot). The final file is normally much smaller than the full
snapshot's blocks once pruning runs, and the card gets those blocks back:

- Serialize the full snapshot into `JOB` scratch to learn `snapshot_len` and
  compute how many blocks each candidate size needs with the exact
  `psx_mc::blocks_for(16 + total)`.
- `min_blocks` is the smallest block count that fits `44 + snapshot_len + 256 B
  audio cap + a minimal input budget` (e.g. 64 B); `max_blocks` is
  `min(4, free_blocks)` from the card.
- Show a small allocation prompt on the pause/record dialog, e.g.
  `RECORDING SIZE: 2 BLOCKS (MAX 4)`, `LEFT/RIGHT` to step
  `min_blocks..=max_blocks`, showing free card blocks and the resulting input
  budget; `Cross` starts, `Circle` backs out. Default is `min_blocks` (1 for
  normal worlds).
- Preflight that the card has at least the selected blocks free. The actual
  write on stop uses the exact blocks for the final file and gives back any
  unused part of the budget to the card.
- `input_cap = blocks_payload_capacity(chosen_blocks) - 44 - 256 - snapshot_len`
  (clamped to `BUF`). Reserving the full snapshot size here guarantees the
  stop-time assembly always fits `BUF` and the chosen block budget even before
  pruning; pruning then shrinks the stored file/card blocks. A fresh-world
  snapshot is roughly 0.6–1 KiB, so choosing 4 blocks leaves ~31 KiB for input,
  roughly 4× the default one-block stream. A Castle Town snapshot (23,031 B)
  under a 4-block budget still reserves its full size while recording and lets
  pruning shrink the final file to the visited chunks afterwards.
- Selecting more than 4 blocks would need either a larger scratch or writing
  parts to the card during recording, which this format deliberately avoids.

### `BUF` / `JOB` use

`save::BUF` never holds snapshot and input simultaneously; the full snapshot
lives in idle `JOB` scratch while recording, and the pruned snapshot is copied
after input only at stop:

```
Recording start:  snapshot -> JOB -> normal load/restore world -> JOB keeps full snapshot
During recording: [ 44 B header ][ events growing up + sim RLE growing down <= input_cap ][ 256 B audio ][ room for pruned snapshot <= snapshot_len ]
At stop:          prune JOB snapshot -> move sim after events, audio after sim, snapshot after audio -> header/checksum -> write one file
Playback:         read one file -> BUF -> parse header -> restore snapshot slice -> replay event + sim streams
```

- At recording start, reserve the layout in `BUF` (header placeholder at 0,
  input from 44, audio at `44 + input_cap`, snapshot room after), serialize the
  full snapshot into `JOB` scratch, clean reload the world from it like a normal
  load, and start capture. Total reserved layout is
  `44 + input_cap + 256 + snapshot_len = chosen payload capacity <= BUF`.
- While recording, events grow from offset 44, the sim-tick RLE grows down from
  the end of the input region, and audio commands go in the fixed
  reserve; no snapshot bytes are in `BUF` yet.
- At stop, prune the `JOB` snapshot in place, copy the pruned bytes into `BUF`
  after `44 + input_len + sim_len + audio_len` (move sim and audio down with forward copies;
  destinations are below sources), fill the header/checksum, and write one
  contiguous file. Then `JOB` is free for the normal card job/other saves.
- Playback reads the single file into `BUF`, parses the header, restores the
  world from the snapshot slice at `44 + input_len + sim_len + audio_len` through the
  normal loader, leaves the input slice in place, and replays. `JOB` is not
  needed during playback.

This keeps all demo state in memory that already exists and leaves the 9.5 KiB
of free link RAM for code and small state only. Demo recording/playback must
refuse or wait if `save::busy()` so `BUF`/`JOB` never conflict with a save job.

`save::serialize` should be factored into a helper that writes into any slice
(`serialize_into(out, player, day)`) and `save::load`'s parsing should be
factored into a helper that restores globals from a `VOXS` payload slice. Keep
the card path, recording snapshot, prune and playback using the same helpers.

## Recording flow

### Entry point and preflight

Add a `RECORD DEMO` row to the pause menu (near SAVE WORLD). Selecting it:

1. Require the game disc: `music::disc_state() == Game` (and jukebox stopped if
   audio CD was active). If not, show `INSERT GAME DISC TO RECORD DEMO` and stay
   in the pause menu.
2. Require a formatted card with enough free blocks and no save job active.
   Serialize the full snapshot into `JOB` scratch to learn its length/blocks,
   compute `min_blocks`/`max_blocks` from the real `psx_mc` block rule and free
   blocks, and prompt for the single-file block allocation
   (`min_blocks..=max_blocks`, default `min_blocks`, max 4). If the card cannot
   fit header + full snapshot + audio cap + minimal input even at 4 blocks, show
   `MEMORY CARD FULL` / `WORLD TOO LARGE FOR DEMO` and refuse before recording.
   Otherwise preflight the selected block count and derive `input_cap` as above.
3. Require a single-region (endless) world (`world_regions() < 2`) for this format; the
   finite 128×128 multi-region format is retired and its edits live in separate
   files. Refuse others explicitly rather than record a different world.
4. Clean reload the world from the snapshot payload in `JOB` behind a
   `PREPARING DEMO` loading screen, using the normal world-load path.
5. Reset the recording state: `frame = 0`, `SIM_TICK = 0`, input/audio buffers
   empty, visited-chunk bitset marked with the starting loaded ring,
   `recording = true`, `paused = false`. Return to gameplay with a small `REC`
   overlay and optionally elapsed time/remaining capacity.

The clean reload is also the easiest way to guarantee the snapshot matches the
recorded start: both recording and playback call the same
`restore_snapshot(payload)` routine (the normal world-load path).

### In-game capture

Each unpaused frame:

1. Poll the real pad, quantise the sticks, and feed the quantised state to the
   normal gameplay code for that frame (so recording and playback see identical
   input).
2. After `sim_n` is known, append the frame state to the input codec if it
   changed from the previous frame; otherwise increment `skip`.
3. Update `frame`/`SIM_TICK` normally.
4. Every ~30 frames, check the drive is still the game disc. If not, freeze the
   game and enter recording pause with a warning.
5. If the jukebox is opened, apply the recording restriction described below and
   append its actions to the audio table.
6. Mark the currently loaded chunk ring in the visited-chunk bitset whenever the
   player crosses a chunk boundary or the dimension changes; collisions retain
   extra edit records, never lose needed ones.

Inputs that open main-loop menus (inventory, crafting strip, chest/furnace
panels, death screen) can stay in the stream because they run in the same
deterministic loop. Interaction paths that open their own modal loops must not
stall playback:

- **Jukebox:** record actions in the audio table; playback applies them and does
  not open the picker UI.
- **Signs:** the read popup and placement editor run as modal UI frames in the
  same input stream (`sim_n = 0`, between gameplay frames). Recording appends
  one modal frame per UI poll; playback consumes those frames to drive the
  same keyboard/popup UI and resumes the game when the recorded modal closes.
  They edit only in-RAM sign state (never the memory card). Any real pad input
  during playback still exits the demo immediately, including inside a modal.
- **Pause/options/controls/cheats/world list/OSK:** never recorded. Pressing
  START during recording opens the normal pause tree with recording suspended
  (simulation paused and frame clock frozen, so no catch-up frames are captured
  while any pause page is open). Playback blocks the pause tree from gameplay,
  but still honors recorded START presses while a crafting/inventory/container
  menu is open: those frames close the menu during recording and are part of
  the input stream, so dropping them would leave playback stuck in the menu.
  Every non-recorded recording frame (pause pages and the frames opening or
  closing them) must also skip the frame's gameplay simulation, world ticks,
  tutorial/swing update, bow reset and deterministic chunk-streaming call, just
  as playback skips those frames entirely; otherwise pausing during a take can
  change chunk residency or visual state on the recording but not the replay
  (the opening-pause frame used to advance one extra streaming slice). Only
  START stays latched across the pause so a still-held close press cannot
  reopen the menu; other menu buttons use the normal recorded edge state on the
  first recorded frame. RESET CHUNK is locked while recording like the other
  simulation-changing pause actions.
- **Card writes during recording:** not captured, but allowed by suspending or
  ending the recording as described under Recording pause and card actions
  below. Playback disables all card writes/format/delete/save paths and never
  includes them in the input stream.

### Recording pause and card actions

While recording, START opens the normal game-menu tree with recording
suspended (world paused and frame clock frozen; the input/audio buffers stay
intact). The pause menu shows a `RECORDING DEMO` status and a
`STOP RECORDING...` row. That row opens the recording stop screen:

- title `STOP RECORDING?`, elapsed time/frames and buffer usage;
- `RESUME RECORDING`;
- `STOP AND SAVE` (prune the `JOB` snapshot to visited chunks, assemble one
  file in `BUF`, write it behind a saving screen with card warning; report
  result and return to game);
- `DISCARD` (throw away the in-RAM take and any partial file, return to game).

Normal pause actions during recording are governed by whether they need the
demo workspace (`BUF` input + `JOB` snapshot) or leave the world:

- **OPTIONS / VIDEO / SOUND / STICKS / GAMEPLAY / CONTROLS / CHEATS:** work
  normally while recording is suspended; leaving back to game resumes recording
  at the next frame with no captured menu frames. Settings changes made during a
  demo are not part of the recorded input stream.
- **SAVE SETTINGS (including card format/blank-card prompt):** pauses recording
  for the blocking card write/format, then resumes when the menu returns to
  game. Settings save uses its own stack record through
  `settings_menu::save_to_card`/`psx_settings::save`, so it does not need `BUF`
  or `JOB`; the demo buffers remain intact.
- **SAVE WORLD:** ends the recording before the world save begins, because the
  world save needs `BUF` and `JOB`. The player is asked to either **save the
  current demo first** (normal STOP AND SAVE flow) or **discard it**, then the
  world save proceeds; `O` cancels. A card-space failure after saving the demo
  reports `MEMORY CARD FULL` for the world save as usual. No save action or its
  frames enter the demo stream.
- **SAVE AND QUIT TO TITLE:** ends the recording the same way (save demo or
  discard after confirmation), then saves the world and exits to the title.
- **LOAD WORLD (and world-list load/create/delete paths):** reads a card into
  `BUF` and replaces the world, so it ends the recording first (save demo or
  discard after confirmation) or is refused if the player cancels. Recording
  never spans a world replacement.

If the game disc is removed while recording, the pause tree opens automatically
with an amber warning `GAME DISC REMOVED`. It cannot resume recording until the
game disc is back; `STOP RECORDING...` still allows saving the buffered take to
the card or discarding it. If a card write is interrupted (card pulled/full),
delete the partial demo file best-effort and report
`CARD REMOVED - DEMO NOT SAVED` / `MEMORY CARD FULL`; the demos menu can also
clean up any orphan demo file that fails header/stream validation.

When stopped by a full input buffer, the recording stop screen appears with
`DEMO BUFFER FULL` and SAVE/DISCARD choices. `DISCARD` never leaves a card file.

### Card write

Use the existing `save.rs` card helpers and `CardJob`/saving screen so demo
writes get the same staged-space preflight and commit waits as a world save.
(Assemble the pruned snapshot into `BUF` first, so `JOB` is free for the card
job.) Write to the first free demo slot; no old file is overwritten. The demo
write must never touch world files, `CUR_SLOT`, `TABLE` or `SAVE_SEQ`. If a write
is interrupted, delete the partial demo file best-effort.

## Playback flow

### Loading

**Card demo:** Open from the Triangle demos menu. Use the existing card loading
screen (`loading::Kind::Load`, text `Loading world from Memory Card Slot 1...`
with the normal do-not-remove-card warning). Read the single demo file into
`BUF`, validate magic/version/caps/lengths/checksum and the input stream, check
the embedded snapshot slice is a valid readable `VOXS` payload, then restore
the world from the snapshot slice through the normal save loader. If invalid,
return to the menu with `BAD DEMO` and leave it available for delete.

**CD demo:** Triggered from the title attract path (see below). Stop/park the XA
scheduler and wait for the drive to be free, present a new loading kind with the
CD text:

```
Loading world from CD...
Do not remove the CD from the drive!
```

CD demos are single files `DEMO1.VXD` through `DEMO8.VXD` in the disc root,
cached at boot with `(lba, size)`. Read the selected file in sectors into `BUF`
(checking the drive/read result between chunks). If the disc disappears or a
read fails, abort immediately back to the title with a warning (for example
`DEMO STOPPED: INSERT GAME DISC`) and do not start playback. Validate/restore the
embedded snapshot slice, then replay the input slice. After the file is in
`BUF`, no further disc data reads occur during the demo; the drive is free for
normal built-in music if the game disc remains present.

### Restoring the starting state

Call the shared `restore_snapshot` routine used by recording and playback:

- parse the `VOXS` payload slice (from the demo file's snapshot section, or from
  the `JOB` snapshot at recording start) through the existing save reader
  (supports current/older VOXS versions);
- set mode flags, player, inventory, hotbar, equipment, chests, furnaces, signs,
  weather, day, wolves and edits;
- `world::reload` around the snapshot player position, `finish_loading`,
  `regrow_from_edits`, `recenter`, unstuck as in `load_game`;
- reset transient state/RNGs exactly as at the recording start (including
  entities, `world_rand`, weather lightning/rain-probe seeds, particle/drop/XP
  and tutorial/crafting transients via `reset_runtime_state`);
- start with `frame = 0`, `SIM_TICK = 0`, no menu open, and mark the session as
  demo playback so card writes/saves/format/delete and normal pause/exit menus
  are disabled.

While demo playback is active, guard the central card/settings APIs too:
`save::begin`/`begin_arrival`/world save/format/delete and settings card writes
refuse or no-op when `demo::playing()`, and the gameplay loop blocks opening the
pause tree, options, card save/load/delete, world list, and quit-to-title paths.
Recorded input (even a corrupt or old stream containing Start/Cross on a menu)
cannot write to the card or exit the game. The only allowed exit is the normal
demo end or real-pad cancel, which returns to the title without saving and
clears `WORLD_DIRTY`.

Do not call `save::note_world`/set `CUR_SLOT`; a demo must not claim or modify a
world slot.

### Running the demo

Integrate demo playback into the existing gameplay loop rather than duplicating
its physics/mob/render logic:

1. Compute/drive `sim_n` from the next demo frame instead of the real-time
   `game_clock` wait. Do not wait for a real tick; render one demo frame per
   loop iteration at the 60 Hz presenter cap.
2. Replace the polled `pad`, left/right sticks with the decoded demo state.
   Keep the real pad separately for exit input.
3. Keep `frame` incrementing once per demo frame, so `frame`-seeded RNG and
   interactions match the recording.
4. Suppress modal interactions that cannot be replayed (jukebox UI,
   card/options/quit/exit); apply recorded jukebox commands from the side table.
   Sign read/edit UI frames are recorded in the input stream and replayed
   inside the modal (RAM only; no memory-card writes). Recorded main-loop input
   (walk/use/break/craft/inventory/chest) runs through the normal code. Card
   writes/format/delete/save and world-exit paths remain disabled for the whole
   playback. Any real pad input immediately exits playback, including from a
   sign modal.
5. Draw the `DEMO` overlay through the normal UI path (small label, e.g. top-right
   or under the HUD); HUD stays as in the concept capture. Optional blinking is
   fine, but do not let overlay drawing alter simulation.
6. End when `frame_count` frames have run. Any real pad Start/Cross/Circle (or a
   single agreed cancel button) also ends the demo. Return to the title through
   the existing `quit_to_title` path after clearing session and setting
   `WORLD_DIRTY = false`; do not save the world.

For a CD demo, poll the drive status periodically (e.g. every 15–30 vblanks).
For every demo (card and CD), if the game disc is gone or swapped for an audio
CD, abort immediately to the title with a warning. Card playback also requires
the game disc at load: its layout revision table is read from the disc together
with the snapshot before the demo loop starts.

No memory-card reads or writes occur inside the demo loop.

## CD demos and title attract mode

### Disc files and tooling

CD demos use the same single-file `.VXD` format and live in the game disc root
with 8.3 uppercase names `DEMO1.VXD` through `DEMO8.VXD` (at most 8 entries). They
are built from the example worlds by a host-side tool (`tools/voxide-tools` or a
small builder in `pc/examples`) that takes a `.voxs` snapshot (already pruned to
the scripted path's chunks) plus a scripted input track and emits `DEMO<n>.VXD`;
commit the small generated files under `assets/demos/` and have `Makefile pack`
pass them to `mkisopsx` with `--file` names matching those root names. They
contain no licensed content.

### Boot scan

The music init path already opens a `psx_io::iso::SectorReader` before the XA
player starts. Extend that boot-time scan (or a second scan in the same reader
session) to locate `DEMO1.VXD..DEMO8.VXD` in the disc root and cache each
`(lba, size)` plus count in a tiny static (8 × 8 B = 64 B). No disc data reads
happen after boot until the title song ends and a demo is chosen.

### Manual continuous attract mode

The title screen's `ATTRACT MODE` button (fifth row under CREDITS) requests a
continuous run of demos. It picks the first demo with the same pool/picker as
title-song-end attract and sets `TITLE_ATTRACT`/`TITLE_DEMO`; after a demo ends
naturally (not on real pad input), the gameplay loop calls `reset_session`,
picks the next demo with `pick_title_attract` (which excludes the just-played
entry when another exists) and loads it directly behind its normal loading
screen, so there is no title screen between demos. Any real controller input
still exits immediately to the title (buttons or stick movement more than 60
counts from the resting centre captured when that demo starts, so an off-centre
DualShock at rest is ignored); load/disc failures set the normal title notice
and return there. Title-song-end attract remains the one-demo trigger.

### Title-song-end hook

Add a consume-once event in `music.rs` when a title-selected song finishes
naturally (`picked == 1`, `Event::Finished` or elapsed ≥ piece length in
`poll`), not when the title is left or a jukebox stop occurs. `main_menu` checks
it while at the title root with no card open and no player input that frame:

- check the memory card for valid recorded demos at choice time and include them in the pool with the cached CD demos (when the drive reports the game disc); pick one entry at random, excluding the demo that played last while another choice exists (last is remembered across quit-to-title and updated by manual plays too), and start CD demo loading;
- if none are available, do nothing;
- if the player is in SETTINGS/CONTROLS/CREDITS or pressing input, clear/ignore
  the event so the game does not hijack a menu.

When a demo ends and returns to the title, `enter_title` starts title music
again; the next demo can trigger after that title song also ends naturally.
Returning from a demo must not immediately re-enter another demo.

### Loading text and removal warnings

Add loading kinds/lines:

- Card demo uses the existing `Kind::Load` memory-card warning screen.
- CD demo has a dedicated kind whose `card_lines`/equivalent shows
  `Loading world from CD...` and `Do not remove the CD from the drive!` (wrap
  cleanly to the 40-column screen; keep the dirt backdrop/cube/bar and brightness
  fix).
- A CD removal during load or playback returns to the title and sets a short
  title-screen warning banner (e.g. `INSERT GAME DISC`/`DEMO STOPPED - REINSERT
  DISC`) for a couple of seconds, or until input. Reuse the existing title notice
  line area (`TITLE_UNREADABLE` location) or the music `REINSERT GAME DISC`
  notice style.

## Player demo list on the card

- `worldlist::menu` keeps worlds clean; `Triangle` opens a `DEMOS` list (a new
  small screen or a mode of the existing list). Footer gets
  `TRIANGLE: DEMOS` when demos exist or always.
- The list scans card directory entries with `demo_slot_of`, shows slot/blocks
  and reads the 44-byte header of each valid demo (via `Card::read`/a first-block
  helper) for the stored world name and duration (`frame_count / 60` or
  `sim_ticks / 60`). Invalid/truncated demo files are shown as `BAD DEMO` or
  cleaned up.
- Controls: Cross = play (loads and runs the demo), Square = delete with the
  same confirm pattern as world delete, Circle = back.
- Deleting calls `card.delete(demo_name)` and refreshes free space. It never
  affects `BESLES-00000VOXIDE..`, `VOXR..`, settings or region files.
- Demos remain hidden from the normal WORLDS list and from the title PLAY list.

## Code touchpoints (planned)

- `game/src/demo.rs` (new): state machine (`Idle`, `Recording`, `RecPaused`,
  `Playback`), input codec encoder/decoder, header/checksum, `BUF` layout
  helpers, visited-chunk bitset/prune orchestration, jukebox side-table, card
  demo list/delete/read/write wrappers and CD demo table/loader. Keep it
  `#[optimize(size)]` and out of hot gameplay paths where possible.
- `game/src/save.rs`: expose `BUF`/card helpers and the idle `JOB` snapshot
  scratch to `demo.rs`; factor `serialize_into(slice, ...)` and `load_payload`
  from `serialize`/`load`; add `demo_slot_of`/`is_demo_file`, space accounting,
  and packed-snapshot edit pruning (or put the walker in `edits.rs` with save
  section offsets); ensure demo names are ignored by `worlds()` and
  `is_world_file` semantics.
- `game/src/main.rs`: recording row in pause menu; recording status/stop screen
  and card-action pause/end rules; clean snapshot restore shared by
  record/playback; demo overlay; inject demo input/`sim_n` into gameplay loop;
  guard modal/quit/save/exit paths; central `demo::playing()` refusal around
  card writes/settings saves; title trigger check; return-to-title warning;
  CD/card loading calls.
- `game/src/music.rs`: title-song-natural-end event, stop/park-for-disc-read
  helper, game-disc presence helper for recording/CD playback, boot-time CD
  demo root scan; ensure title/demo scheduler restart behavior.
- `game/src/jukebox.rs`: recording filter (built-in only, no audio-CD entries)
  and action recording hook; close/pause if recording loses the game disc.
- `game/src/worldlist.rs`: Triangle demos menu, delete confirm, footer hint,
  read header info.
- `game/src/loading.rs`: `Kind::DemoCD` lines, optional `Kind::DemoPrep`/
  `Kind::DemoSave`, exact CD loading text; brightness-overlay repaint rule
  already applies.
- `game/src/menu_tree.rs`/`menus.rs`: `RECORD DEMO` row/outcome in pause tree
  (title tree unchanged); `menus::Out::RecordDemo`/`Recording` handling.
- `Makefile`/`mkisopsx`: package `assets/demos/DEMO<n>.VXD` into the disc root
  with `--file`; host tool to build `.VXD` from `.voxs` + scripted input.
- `pc` port: keep save format/world rules untouched; host demo builder/inspector
  can live in `tools/` and shared codec can be ported later if the feature
  becomes cross-platform.

## RAM / size budget

- No new big buffers: demo workspace is `save::BUF` (`32,560 B`) only; a
  disc-loaded frozen layout revision uses the idle `save::JOB` scratch during
  playback (never during recording, where JOB holds the snapshot).
- New statics are small: recording/playback state, decode cursor/previous
  state, visited-chunk bitset (~256 B), CD demo cache (<= 64 B), maybe card demo
  header scratch if not reusing stack; target well under 0.5 KiB of `.bss`.
- New code is the main cost: codec (~0.5–1 KiB), recording-pause UI (~0.5–1 KiB),
  card menu/loader (~1 KiB), CD trigger/loader (~0.5–1 KiB). The 0.8.1 shipping
  link has only **9,560 B free RAM** (code+data+bss); run `make compile`,
  `make pgo-order`/refresh the layout if the linker refuses stale layout, and
  measure before shipping. If it is too tight, trim cold paths with
  `#[optimize(size)]` and keep the codec/card code out of hot rendering paths.
- Code/data growth reduces free RAM directly; treat demo work as needing a size
  pass like any other PS1 feature and update `LIMITS.md`/changelog when it ships.

## Implementation order

1. **Core + host tests:** `demo.rs` header/codec/checksum; `serialize_into` and
   payload-slice loader; packed snapshot prune helper; `JOB` scratch helper;
   codec/prune round-trip/fuzz/truncation tests in `tools/host-tests`.
2. **Card record/playback:** `JOB` snapshot write/restore + clean reload, visited
   bitset, input capture, recording pause save/discard, block-budget preflight,
   stop-time prune/assemble/write one file, demo list/delete on Triangle,
   playback snapshot-slice-then-input injection and `DEMO` overlay. Verify no
   world file/save changes and no leftover partial file on failure.
3. **Recording guards:** game disc required, periodic disc check/auto-pause,
   jukebox built-in-only filter + audio side-table, full-buffer auto-stop, card
   failure cleanup.
4. **CD attract mode:** disc file pack scan, title-song-end event, CD loading
   screen text/removal warnings, random selection/return-to-title loop, host
   `.VXD` builder and `assets/demos/` packaging.
5. **Tuning/size/tests/docs:** measure real recordings (event density, blocks
   used), adjust quantisation/codec if needed, PGO layout refresh, docs/README
   note, emulator gate journey + real hardware check.

## Verification plan

- **Host tests:** codec encode/decode for neutral/idle/held/rapid-turn/random
  streams; varint boundaries; `sim_n` changes; malformed/truncated/overlong
  streams; header checksum; snapshot pruning keeps every edit touching a marked
  chunk (including cross-chunk boxes/lines/ribbons) and drops unvisited ones;
  single-file layout/BUF budget; demo slot parsing vs world slot parsing; no
  collision between demo names and `worlds()`/`is_world_file`/`space()`.
- **Emulator gate journey:** boot, create/load world, open pause menu, choose
  demo blocks, start recording, script inputs (walk/look/place), open the pause
  menu during recording and verify SAVE SETTINGS pauses and resumes recording,
  then verify SAVE WORLD / SAVE AND QUIT ends recording with explicit
  save/discard choice; enter Triangle demos menu, play demo, compare a demo
  receipt/world state at a fixed frame against the recording run; let demo end
  and assert return to title; delete demo and assert blocks freed; run a card
  demo with recorded menu/save/exit inputs and assert `card_unchanged` and no
  world save/exit occurs during playback.
- **CD demo journey:** boot test disc with a `DEMO1.VXD`, wait for title song end
  (music-lab short length if available), assert CD loading text/world playback
  and return to title; simulate disc removal during load/playback (gate drive
  action or card/disc fault hook) and assert return to title + warning.
- **Recording disc removal:** remove disc mid-recording and assert recording
  pause warning, stop/discard behavior, and no leftover file on card.
- **Hardware:** verify card write progress/commit, recording frame rate, playback
  timing, CD eject warning and brightness overlay on real PS1.

## Recommended defaults (locked unless changed)

- Per-recording whole-file block budget selectable at start:
  `min_blocks..=min(4, free_blocks)`, default `min_blocks` (1 for normal
  worlds); actual file uses only the blocks it needs after snapshot pruning.
- Audio cap `256 B`, header `44 B`, `input_cap = selected block capacity -
  40 - 256 - full_snapshot_len`; full snapshot lives in idle `save::JOB` scratch
  while recording, input in `BUF`.
- Event/RLE input with quantised sticks (`raw & 0xFC`), varint skip, bitmask
  field deltas, recorded `sim_n`; playback ignores wall-clock catch-up.
- Recording starts from a clean reload of a full `VOXS` snapshot; transient
  entities cleared; RNGs reset; `frame = SIM_TICK = 0`.
- One hidden single file per demo: `BESLES-00000VXDEMO01..99`, title
  `VOXIDE DEMO`, containing header + input + audio + pruned snapshot.
- Card demos via Triangle on WORLDS; CD demos only in title-song-end attract
  mode; demo end / real Start/Cross/Circle exits to title.
- CD demo files `DEMO1.VXD..` in disc root, scanned at boot; loading text
  `Loading world from CD...` / `Do not remove the CD from the drive!`.
- Full starting snapshot held in idle `save::JOB` scratch during recording,
  loaded like a normal world, pruned to visited chunks at stop so the single
  demo file stays small on the card.
- Playback disables all card writes/format/delete/save and exit paths; only
  demo end or real-pad cancel returns to title without saving.
- Recording is suspended by menu/options/Save Settings and ended by
  Save World / Save and Quit / Load World after explicit save-demo-or-discard
  choice; card writes/exit actions never enter the input stream.
- Built-in jukebox actions recorded in a side table; audio CDs blocked while
  recording; remove-disc during recording auto-opens the pause/recording
  warning with stop/save or discard.
