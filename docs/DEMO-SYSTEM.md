# Demo system — recording and attract playback (PS1 design)

Status: design proposal, not implemented. This is the recommended shape for the
demo system on the PS1 build. It fits the existing 0.8.1 engine, keeps VOXS v24
and the memory-card layout unchanged, and needs no new large static buffer.

## Summary

A demo is a **deterministic replay of player input** from a saved starting world
snapshot. It is not a video, does not store frames or sound, and does not need
to stream from the CD during playback.

One demo is one hidden memory-card file:

- a small header;
- an event-compressed input stream whose recording budget is chosen at start in
  memory-card data blocks (default 1 block, selectable up to the card/RAM limit);
- an optional tiny jukebox-command table;
- a normal `VOXS` world snapshot of the starting state.

The whole file is self-contained: the snapshot is created when recording starts,
so the world does not need to be saved separately and the demo survives deleting
or changing ordinary world slots. Playback reads the file once into the existing
`save::BUF` scratch area and runs the normal gameplay loop with recorded input.

CD demos use the same file format but live as files in the game disc's root
directory. They are selected randomly when the title song finishes naturally and
play as attract mode.

## Goals and constraints

Required behaviour:

- Record from the pause menu while the game disc is inserted.
- Store only the starting world state and compressed input; no card saves during
  demo playback.
- Let the player choose how many memory-card data blocks ("slots") one
  recording may use at start, so longer demos can be recorded; one block is the
  default/minimum, and the saved file uses only the blocks it actually needs.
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
- Removing the game disc during a CD demo load or playback immediately returns
  to the title with a warning.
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
   - clear transient entities and reset session RNGs
     (`mob::reset_session`, `tnt::reset_session`, `world::reset_session`,
     `weather::reset`/restore, `clear_world_entities`, `torch_forget`,
     `redstone::reset`, `sleep::cancel`, `bow::reset`);
   - set local `frame = 0` and `SIM_TICK = 0`.
3. Start recording from that state.

This means recording begins with a brief reload (behind a small
`PREPARING DEMO` loading screen) and does not carry in-flight arrows, dropped
items, particles, TNT or wild mobs into the demo. That is a deliberate, honest
trade-off: the demo starts from the same clean world a save/load would produce,
and recording and playback cannot diverge at frame zero.

For the same reason, record `sim_n` per frame and replay that value directly.
Playback must not use wall-clock catch-up: one demo frame is one rendered frame,
advancing exactly the recorded `sim_n` sub-ticks and incrementing `frame` once.
On a slower playback frame the demo may run slightly slow in real time; it will
not desync the simulation. The presenter should be capped to 60 Hz during demo
playback so a fast frame does not race.

## Input stream

### Per-frame state

Capture and replay this state for every gameplay frame:

| Field | Size | Notes |
| --- | ---: | --- |
| `buttons` | `u16` | `ButtonState::bits()` |
| `left_x`, `left_y` | `u8` each | raw pad bytes, centred at `0x80` |
| `right_x`, `right_y` | `u8` each | raw pad bytes, centred at `0x80` |
| `sim_n` | `u8` | fixed 60 Hz sub-ticks this frame advanced (typically 1..=3) |

**Quantise sticks before feeding the game while recording**: clear the low two
bits of each stick byte (`raw & 0xFC`), which keeps `0x80` centred and gives 64
levels. The game receives the quantised value during recording, so playback
feeds the exact same value and stays deterministic. The low-bit jitter is not
lost gameplay: deadzones and response curves already smooth it.

Buttons and sticks are recorded from the polled pad only for frames that are
part of the demo. Pause/recording-pause frames are not captured and must not
advance `frame` or consume a catch-up burst from the game clock while open.

### Event/RLE encoding

Raw 6–7 bytes per frame would cap a one-block stream at roughly 44 s at 30 fps.
Use change events instead:

- Keep the previous state, initially neutral (`buttons = 0`, sticks `0x80`,
  `sim_n = 1`).
- For each recorded frame:
  - if the state equals the previous state, increment `skip`;
  - otherwise emit:
    - `skip` as an unsigned LEB128 varint (unchanged frames before this event);
    - one `u8 mask` of changed fields:
      - bit 0: `buttons` changed → `u16` new value XOR previous (LE);
      - bit 1: `left_x` changed → `u8` new value;
      - bit 2: `left_y` changed → `u8` new value;
      - bit 3: `right_x` changed → `u8` new value;
      - bit 4: `right_y` changed → `u8` new value;
      - bit 5: `sim_n` changed → `u8` new value;
      - bits 6–7: reserved, must be 0.
  - update the previous state.
- `frame_count` and `sim_ticks` live in the header, so the last state simply
  holds until the end. The decoder must reject malformed varints, unknown mask
  bits, truncation and streams that would exceed `frame_count`.

This makes holding a direction, standing still, or holding a button cost almost
nothing. An active walk/turn demo becomes a few bytes per input change rather
than 6 bytes every frame. Start with this codec; if measurements show rapid
analog turns still exceed one block too early, add nibble-packed stick deltas as
a v2 codec (keep the same header and bump the version). Do not use a general
purpose compressor: code size and RAM matter more than a few bytes here.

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

## Demo file format (v1)

### Card names

Use hidden game files with the same 20-byte BIOS name shape as worlds:

- `BESLES-00000VXDEMO01` through `BESLES-00000VXDEMO99`
- file title: `VOXIDE DEMO`

The prefix differs from `VOXIDE01..99` (`VXDEMO` vs `VOXIDE`), so
`world_slot_of`/`worlds()` never list demos in WORLDS. Add `demo_slot_of` and
`is_game_file` beside the world helpers so card space accounting does not call
them other games' files; add a `demos` block count to `save::Space` (or fold it
into this game's files in the create-world space display). The console BIOS
memory-card manager still shows them as ordinary save files; that is a platform
feature, not a bug.

### Layout

All integers little-endian.

Header, 40 bytes:

| Offset | Size | Field |
| ---: | ---: | --- |
| 0 | 4 | magic `VXDM` |
| 4 | 2 | format version `1` |
| 6 | 2 | flags (bit 0 = audio command table present) |
| 8 | 4 | `frame_count` |
| 12 | 4 | `sim_ticks` total |
| 16 | 2 | `input_len` |
| 18 | 2 | `audio_len` |
| 20 | 4 | `snapshot_len` |
| 24 | 4 | checksum (FNV-1a over header with checksum zeroed + body) |
| 28 | 8 | world display name (for the demo list) |
| 36 | 4 | reserved (0) |

Body, in order:

1. `input_len` bytes of event stream;
2. `audio_len` bytes of 7-byte jukebox command records (present when flag bit 0);
3. `snapshot_len` bytes of a standard `VOXS` payload (the starting world).

Total `40 + input_len + audio_len + snapshot_len` must fit `save::BUF`
(`32,560 B`) and the block budget chosen at recording start. Use the exact card
rule (`psx_mc::blocks_for(16 + total)`, with the existing 16-byte container
allowance) when preflighting:

- `chosen_blocks` is in `1..=MAX_BLOCKS`, where `MAX_BLOCKS` is the smaller of
  the card's free data blocks and the buffer's block capacity;
- `audio_len <= 256 B`;
- `snapshot_len` leaves at least the minimum input budget (e.g. 64 B) inside the
  chosen blocks and `save::BUF`;
- the file uses only the blocks the final length needs — the chosen allocation
  is a maximum budget, not zero-padded blocks.

### Recording-size budget (memory-card blocks)

Allow a per-recording block allocation choice at start:

- Serialize the starting snapshot first (into `BUF`) to learn `snapshot_len`.
- Compute `min_blocks` from the header + snapshot + audio cap + a small minimum
  input; compute `max_blocks` from the card's free blocks and from `save::BUF`
  capacity. With `BUF = 32,560 B`, four blocks are the practical ceiling
  (`blocks_for(16 + len) <= 4` gives up to ~32,496 payload bytes); choosing more
  slots than that would need either a larger scratch or writing parts to the
  card during recording, which v1 deliberately avoids.
- Show a small allocation prompt on the pause/record dialog: e.g.
  `RECORDING SIZE: 2 BLOCKS (MAX 4)`, `LEFT/RIGHT` to step
  `min_blocks..=max_blocks`, showing free card blocks and the resulting budget;
  `Cross` starts, `Circle` backs out. Default is 1 block (or `min_blocks` if the
  snapshot itself requires more).
- Preflight that the card has at least the selected blocks free; the actual
  write on stop uses the exact blocks for the final file and gives back any
  unused part of the budget to the card.
- `input_cap = chosen_payload_capacity - 40 - 256 - snapshot_len`, clamped to
  `BUF`; recording auto-stops when that cap is reached. A fresh-world snapshot is
  roughly 0.6–1 KiB, so choosing 4 blocks leaves ~31 KiB for input, roughly four
  times the default one-block stream.

The snapshot budget still covers every existing example world (largest is Castle
Town at 23,031 B) and nearly every normal save. If the snapshot cannot fit even
the maximum useful allocation, refuse before recording with a clear
`WORLD TOO LARGE FOR DEMO` message. Do not try to prune edits in v1: a full
snapshot makes recording and playback provably identical. If pruning becomes
necessary later, it must preserve every edit that could touch a visited chunk
and be validated as a normal VOXS payload; treat that as a separate optimisation.

With the default one-block budget, a demo of a fresh unedited world (snapshot
around 0.6–1 KiB) fits short/medium event-compressed lengths in **one card
block**; selecting 2–4 blocks extends it proportionally for longer or busier
demos. Deleting a demo deletes its one file.

`save::serialize` should be factored into a helper that writes into any slice
(`serialize_into(out, player, day)`) and `save::load`'s parsing should be
factored into a helper that restores globals from a `VOXS` payload slice. Keep
the card path using the same helpers.

### `BUF` use while recording

`save::BUF` is reserved for the whole recording session. Let `total_cap` be
the chosen block budget's payload capacity (capped to `BUF.len()`); after
serializing the snapshot, place it at the tail of that region and compute the
usable input cap:

```
[ 40 B header ][ input <= input_cap ][ 256 B audio cap ][ snapshot_len ][ unused pad ]
|<---------------------------- total_cap (<= 32,560 B) --------------------------->|
```

- At recording start, serialize the snapshot (temporarily at the start of
  `BUF`), choose the block budget, then move the snapshot to
  `total_cap - snapshot_len` (copy backwards so the overlap is safe) and compute
  `input_cap = total_cap - 40 - 256 - snapshot_len`.
- Build the snapshot and clean reload first, then start writing input into the
  fixed front region while playing. The snapshot tail remains untouched.
- At stop, compact audio down to `40 + input_len` and the snapshot down to
  `40 + input_len + audio_len` (forward copies; destinations are below sources),
  fill in the header and checksum, then write the contiguous file to the card.
  The file's real length determines its blocks; the unused tail of the chosen
  budget is not written.
- Playback reads the whole file into `BUF` and uses the header lengths to slice
  input, audio and snapshot.

This keeps all demo state in memory that already exists and leaves the 9.5 KiB
of free link RAM for code and small state only.

## Recording flow

### Entry point and preflight

Add a `RECORD DEMO` row to the pause menu (near SAVE WORLD). Selecting it:

1. Require the game disc: `music::disc_state() == Game` (and jukebox stopped if
   audio CD was active). If not, show `INSERT GAME DISC TO RECORD DEMO` and stay
   in the pause menu.
2. Require a formatted card with enough free blocks. Serialize the snapshot into
   `BUF` to learn its length, compute `min_blocks`/`max_blocks` from the real
   `psx_mc` block rule and free blocks, and prompt for the recording block
   allocation (`min_blocks..=max_blocks`, default 1 or `min_blocks`). If the card
   cannot fit the header + snapshot + audio cap + a minimal input even at the
   largest useful allocation, show `MEMORY CARD FULL` and refuse before
   recording. Otherwise preflight the selected block count and derive
   `input_cap` from the selected budget exactly as above so the take cannot
   become unsaveable.
3. Require a single-region (endless) world (`world_regions() < 2`) for v1; the
   finite 128×128 multi-region format is retired and its edits live in separate
   files. Refuse others explicitly rather than record a different world.
4. Clean reload from the snapshot behind a loading screen (`PREPARING DEMO`).
5. Reset the recording state: `frame = 0`, `SIM_TICK = 0`, input/audio buffers
   empty, `recording = true`, `paused = false`. Return to gameplay with a small
   `REC` overlay and optionally elapsed time/remaining capacity.

The clean reload is also the easiest way to guarantee the snapshot matches the
recorded start: both recording and playback call the same
`restore_snapshot(payload)` routine.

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

Inputs that open main-loop menus (inventory, crafting strip, chest/furnace
panels, death screen) can stay in the stream because they run in the same
deterministic loop. Interaction paths that open their own modal loops must not
stall playback:

- **Jukebox:** record actions in the audio table; playback applies them and does
  not open the picker UI.
- **Signs:** playback ignores the read action (no simulation state changes).
- **Pause/options/controls/cheats/world list/OSK:** not recorded; pressing START
  during recording opens the recording pause screen below, and playback blocks
  these menus entirely.
- **Card save/load/format/delete:** blocked during recording and playback.

### Recording pause screen

While recording, START opens a dedicated modal screen (not the normal pause
tree), with the simulation paused and the frame clock frozen so no catch-up
frames are recorded while it is open:

- title `RECORDING DEMO`, elapsed time/frames and buffer usage;
- `RESUME RECORDING`;
- `STOP AND SAVE` (finish buffer, compact, write the demo file behind a saving
  screen with card warning; report result and return to game);
- `DISCARD` (throw away the in-RAM take and any partial file, return to game).

If the game disc is removed while recording, it opens this screen automatically
with an amber warning `GAME DISC REMOVED`. It cannot resume until the game disc
is back; `STOP AND SAVE` still saves the buffered take to the card, and
`DISCARD` deletes/abandons any leftover data. If a card write is interrupted
(card pulled/full), delete the partial demo file best-effort and report
`CARD REMOVED - DEMO NOT SAVED` / `MEMORY CARD FULL`; the demos menu can also
clean up any orphan demo file that fails header validation.

When stopped by a full input buffer, the same screen appears with
`DEMO BUFFER FULL` and SAVE/DISCARD choices.

### Card write

Use the existing `save.rs` card helpers and `CardJob`/saving screen so a demo
write gets the same staged-space preflight and commit waits as a world save.
Write to the first free demo slot (or a newly freed slot); no old file is
overwritten. The demo write must never touch world files or `CUR_SLOT`/
`TABLE`/`SAVE_SEQ`.

## Playback flow

### Loading

**Card demo:** Open from the Triangle demos menu. Use the existing card loading
screen (`loading::Kind::Load`, text `Loading world from Memory Card Slot 1...`
with the normal do-not-remove-card warning), read the whole file into `BUF`, and
validate magic/version/caps/lengths/checksum and the input stream. If invalid,
return to the menu with a message.

**CD demo:** Triggered from the title attract path (see below). Stop/park the XA
scheduler and wait for the drive to be free, present a new loading kind with the
CD text:

```
Loading world from CD...
Do not remove the CD from the drive!
```

Read the selected root-directory file cached at boot into `BUF` in sectors,
checking the drive/read result between chunks. If the disc disappears or a read
fails, abort immediately back to the title with a warning (for example
`DEMO STOPPED: INSERT GAME DISC`) and do not start playback. After the file is in
`BUF`, no further disc data reads occur during the demo; the drive is free for
normal built-in music if the game disc remains present.

### Restoring the starting state

Call the shared `restore_snapshot` routine used by recording:

- parse the embedded `VOXS` payload through the existing save reader (supports
  current/older VOXS versions);
- set mode flags, player, inventory, hotbar, equipment, chests, furnaces, signs,
  weather, day, wolves and edits;
- `world::reload` around the snapshot player position, `finish_loading`,
  `regrow_from_edits`, `recenter`, unstuck as in `load_game`;
- reset transient state/RNGs exactly as at the recording start;
- start with `frame = 0`, `SIM_TICK = 0`, no menu open, and mark the session as
  demo playback so card writes/saves and normal pause menus are disabled.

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
4. Suppress modal interactions that cannot be replayed (jukebox UI, signs,
   card/options/quit); apply recorded jukebox commands from the side table.
   Recorded main-loop input (walk/use/break/craft/inventory/chest) runs through
   the normal code.
5. Draw the `DEMO` overlay through the normal UI path (small label, e.g. top-right
   or under the HUD); HUD stays as in the concept capture. Optional blinking is
   fine, but do not let overlay drawing alter simulation.
6. End when `frame_count` frames have run. Any real pad Start/Cross/Circle (or a
   single agreed cancel button) also ends the demo. Return to the title through
   the existing `quit_to_title` path after clearing session and setting
   `WORLD_DIRTY = false`; do not save the world.

For a CD demo, poll the drive status periodically (e.g. every 15–30 vblanks).
If the game disc is gone or swapped for an audio CD, abort immediately to the
title with a warning. For a card demo, a missing game disc only affects optional
jukebox/ambient music; it does not stop playback.

No memory-card reads or writes occur inside the demo loop.

## CD demos and title attract mode

### Disc files and tooling

CD demos use the same `.VXD` format and live in the game disc root with 8.3
uppercase names `DEMO1.VXD` through `DEMO8.VXD` (at most 8 entries). They are
built from the example worlds by a host-side tool (`tools/voxide-tools` or a
small builder in `pc/examples`) that takes a `.voxs` snapshot plus a scripted
input track and emits `DEMO<n>.VXD`; commit the small generated files under
`assets/demos/` and have `Makefile pack` pass them to `mkisopsx` with `--file`
names matching those root names. They contain no licensed content.

### Boot scan

The music init path already opens a `psx_io::iso::SectorReader` before the XA
player starts. Extend that boot-time scan (or a second scan in the same reader
session) to locate `DEMO1.VXD..DEMO8.VXD` in the disc root and cache each
`(lba, size)` plus count in a tiny static (8 × 8 B). No disc data reads happen
after boot until the title song ends and a demo is chosen.

### Title-song-end hook

Add a consume-once event in `music.rs` when a title-selected song finishes
naturally (`picked == 1`, `Event::Finished` or elapsed ≥ piece length in
`poll`), not when the title is left or a jukebox stop occurs. `main_menu` checks
it while at the title root with no card open and no player input that frame:

- if CD demos are cached and the drive reports the game disc, pick one at random
  and start CD demo loading;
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
  and reads the 40-byte header of each valid demo (via `Card::read`/a first-block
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
  helpers, jukebox side-table, card demo list/delete/read/write wrappers and
  CD demo table/loader. Keep it `#[optimize(size)]` and out of hot gameplay
  paths where possible.
- `game/src/save.rs`: expose `BUF`/card helpers to `demo.rs`; factor
  `serialize_into(slice, ...)` and `load_payload` from `serialize`/`load`;
  add `demo_slot_of`/`is_demo_file` and space accounting; ensure demo names are
  ignored by `worlds()` and `is_world_file` semantics.
- `game/src/main.rs`: recording row in pause menu; recording-pause screen;
  clean snapshot restore shared by record/playback; demo overlay; inject demo
  input/`sim_n` into gameplay loop; guard modal/quit/save paths; title trigger
  check; return-to-title warning; CD/card loading calls.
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

- No new big buffers: demo workspace is `save::BUF` (`32,560 B`) only.
- New statics are small: recording/playback state, decode cursor/previous
  state, CD demo cache (<= 64 B), maybe card demo header scratch if not reusing
  stack; target well under 256 B of `.bss`.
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
   payload-slice loader; codec round-trip/fuzz/truncation tests in
   `tools/host-tests`.
2. **Card record/playback:** clean snapshot reload, recording capture, recording
   pause save/discard, card preflight/write, demo list/delete on Triangle,
   playback injection and `DEMO` overlay. Verify no world file/save changes.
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
  streams; header checksum; snapshot length caps; demo slot name parsing vs
  world slot parsing; card block preflight exactness; no collision between
  demo names and `worlds()`/`is_world_file`/`space()`.
- **Emulator gate journey:** boot, create/load world, open pause menu, start
  recording, script inputs (walk/look/place), open recording pause, stop+save,
  assert one demo file on card and no world file changed; enter Triangle demos
  menu, play demo, compare a demo receipt/world state at a fixed frame against
  the recording run; let demo end and assert return to title; delete demo and
  assert blocks freed; run a card demo with save/quit inputs masked to prove no
  card writes.
- **CD demo journey:** boot test disc with a `DEMO1.VXD`, wait for title song end
  (music-lab short length if available), assert CD loading text/world playback
  and return to title; simulate disc removal during load/playback (gate drive
  action or card/disc fault hook) and assert return to title + warning.
- **Recording disc removal:** remove disc mid-recording and assert recording
  pause warning, stop/discard behavior, and no leftover file on card.
- **Hardware:** verify card write progress/commit, recording frame rate, playback
  timing, CD eject warning and brightness overlay on real PS1.

## Recommended defaults (locked unless changed)

- Per-recording block budget selectable at start: `min_blocks..=max_blocks`
  (default 1 block, capped by free card blocks and `save::BUF`; four data blocks
  are the practical ceiling in v1). Actual file uses only the blocks it needs.
- Audio cap `256 B`, header `40 B`, and `input_cap = selected block budget -
  40 - 256 - snapshot_len` inside `save::BUF`.
- Event/RLE input with quantised sticks (`raw & 0xFC`), varint skip, bitmask
  field deltas, recorded `sim_n`; playback ignores wall-clock catch-up.
- Recording starts from a clean reload of a full `VOXS` snapshot; transient
  entities cleared; RNGs reset; `frame = SIM_TICK = 0`.
- One hidden file per demo: `BESLES-00000VXDEMO01..99`, title `VOXIDE DEMO`.
- Card demos via Triangle on WORLDS; CD demos only in title-song-end attract
  mode; demo end / real Start/Cross/Circle exits to title.
- CD demo files `DEMO1.VXD..` in disc root, scanned at boot; loading text
  `Loading world from CD...` / `Do not remove the CD from the drive!`.
- Built-in jukebox actions recorded in a side table; audio CDs blocked while
  recording; remove-disc during recording auto-opens the recording pause screen
  with stop/save or discard.
