# My VoXide changes (notes as of 2026-12-20)

## Where everything is

| Work | Branch | Folder | Pushed to my fork? |
| --- | --- | --- | --- |
| Height limit fix (issue #3, PR #4) | `fix-height-limit-items` | `~/.build/voxide` | yes |
| Tutorial setting fix (issue #5, PR #6) | `fix-tutorial-setting` | `~/.build/voxide-tutorial` | yes |
| Both fixes together | `combined-fixes` | `~/.build/voxide-combined` | yes |
| Fixed-world work (both fixes, UI safe area, model viewer, chunk reset; regions abandoned) | `fixed-world` | `~/.build/voxide-regions` | **no** |

Both PRs were open when last checked. Each regenerates `pgo/voxide.layout`, so
whichever is merged second will conflict there: regenerate it, don't hand-merge.

## Build

```bash
cd ~/.build/voxide-regions
T=~/.cache/voxide-toolchain
export RUSTUP_HOME=$T/rustup CARGO_HOME=$T/cargo PATH=$T/cargo/bin:$PATH
make disc GAME_NAME=VoXide-thps           # -> dist/voxide.cue + .bin
make host-tests
```

`GAME_NAME` keeps the copy in `~/Downloads/ps1 games/` from overwriting others.

After changing game code, `make disc` may fail because the layout is stale.
Regenerate it first:

```bash
make pgo-order FRONTEND=$T/PSoXide-emulator/target/release/frontend
```

## Hardware testing (temporary policy, 2026-12-23)

- All hardware testing uses the lower-quality CD-R spindle for now (the first
  burn under this policy was VoXide Deluxe 0.9.1 on a CMC Magnetics CD-R).
- Only burn/test major milestones on hardware unless the user specifically
  asks for the latest version. Keep the good media for real releases or when
  the user wants it.

## Regions: abandoned

The finite 128x128 multi-region experiment (`regions-poc`, the walled / looping
1-4 region worlds, border crossings and per-region VOXR files) is **abandoned**.
We decided not to take VoXide in that direction. Some legacy region code and
save compatibility remain in the tree, but it is not a current feature and
should not guide new work or testing.

In its place, players keep the normal endless streaming world and can reset
parts of it directly from **OPTIONS > GAMEPLAY > RESET CHUNK...**:

- Lists the loaded chunks in the 5x5 ring around the player that contain edits,
  with their coordinates, edit counts and a `HERE` marker on the player's chunk.
- Square marks or unmarks a chunk (`[ ]` / `[X]`), and the footer shows
  `MARKED: n`.
- Cross confirms the marked chunks (or the highlighted chunk when none are
  marked), clears their edits and removes their chests and furnaces, then
  reloads the world once. Edits in every other chunk are kept.
- The confirmation screen shows the number of chunks and total edits freed,
  and the HUD reports `CHUNK RESET` / `CHUNKS RESET`.
- Circle goes back from the confirmation to the list, or from the list to the
  menu. If no loaded chunks have edits, it reports `NO EDITS IN LOADED CHUNKS`.

The packed save work from the same branch is retained; only the finite-region
direction was dropped.

## Other fixed-world notes

- UI SAFE AREA (Video Settings: 100% / 90% / 80% / 75%) scales the HUD, menus,
  on-screen keyboard and loading/world screens toward screen centre for CRT
  overscan.
- The PC model viewer lives at `tools/model-viewer/viewer.py` (`make
  model-viewer`), with headless contact sheets via `--all`.
- The JUKEBOX block (crafted from 8 planks + a diamond at a crafting table)
  plays the soundtrack or CD-DA tracks from an inserted audio CD, with ONCE /
  LOOP / ALL modes and a safe-area-aware picker.
- Signs store their text in 16 slots; the block cell's palette state carries
  the slot index (`bstate::SIGN_STATES`), so signs cost no position table and
  survive saves through the version 19 sign section. Maximum message: 4 x 16
  ASCII characters. To keep the boot fit, `MAX_AO_QUADS` dropped from 1024 to
  896 (overflow faces draw flat); the 2026-12-21 RAM trim took it to 768, then
  640 for the boxed edit store, then 384 for world-coordinate boxes (0.6.1),
  along with `ARENA_PER_SLOT` 1280 -> 1248, then 1224 for the gate/receipts
  headroom. The 0.6.0 shipping map has 17,416 B free; 0.6.1 has 17,960 B free;
  0.6.2 has 19,752 B free after removing the spawn/arrival pocket carve and
  adding the grass sweep (0.5.2 had 30,200 B; 0.5.1 10,856 B); 0.7.0
  refreshed the PGO profile/layout and has 34,088 B free. `MAX_FACES`
  stays 3000 to keep the per-chunk sea-floor headroom.
- 0.6.0 stores edits as disjoint 5 B axis-aligned boxes per chunk (4,096
  records; v21 card format 3/4/5 B records). A wall/floor/cuboid of one block
  is one record; overwrites split a box, `sync_chunk` splits base matches out
  while room allows.
- 0.6.1 moves the box store to world coordinates (8 B per box, 4,096 records;
  up to 128 cells per horizontal axis, x/z ±16,384 blocks; v22 card format
  adds a 6 B world-box record). Cross-chunk walls/floors/lines are one record,
  v21 chunk-local boxes merge on load, chunk clear/sync clip cross-chunk boxes,
  and `MAX_AO_QUADS` is 384 to fit. See `docs/EDIT-BOXES.md`.
- 0.6.2 adds grass growth: open dirt touching grass anywhere in its 3x3x3
  neighbourhood rolls 5/20 once per ~minute (a 114-cell/tick sweep of the load
  ring); conversions are logged edits, skipped while full. Removes the legacy
  5x5x6 spawn/arrival pocket carve so spawning/loading/travel no longer delete
  nearby blocks; return portals only clear/log their own footprint and walk-in.
- 0.7.0 QOL: pick-block, death point, world metadata/default selection,
  unsaved-change guard, normal coordinates option, vertical look speed, toggle
  sprint/sneak, stack drops, held Triangle quick-move + hotbar sort, durability
  warnings, furnace status, leaf decay and 2-block fence collision. The PGO
  profile was refreshed with `make pgo-collect` (the unprofiled collect twin
  must fit the boot stack gap) and the layout with `make pgo-order`.
- 0.7.1 unreleased: first-class diagonal line edit records (8-byte record plus
  a 4 KiB line-flag array, canonical 10 directions, length 2..128), VOXS v23
  (line in the 6-byte world record with payload top nibble 0xF; v22 still
  loads), and double-door placement with a hinge bit (extra door states
  16..31 stored after all original ext ids, so old saves keep decoding
  unchanged; each leaf opens outward from its own hinge). The refreshed 0.7.1
  link has 14,376 B free. Also in 0.7.1: v22+ packed saves load
  through a direct canonical append (avoiding the quadratic overlap/merge
  scans that froze the loading screen on a full town save), the duplicate
  edit re-apply/remesh after a reload was removed, and leaves no longer decay
  at loaded-chunk edges because their trunk's neighbor chunk is unloaded.
- 0.7.2: coalescing pass for fragmented AIR edits at save/load.
  Random leaf decay left dozens of AIR boxes where a few cover the same cells;
  `Edits::compact_air()` reboxes wholly-contained AIR boxes/lines in overlapping 16x16x16
  chunk windows (y stepped by 8) with a greedy maximal-box pass, only when it strictly
  reduces the record count. 512 B bit-packed 16x16x16 scratch grid in the edit store. The WORLDS
  menu now shows `READING THE MEMORY CARD IN SLOT 1...` before the synchronous
  card scan (and when refreshing after a delete). Refreshed link has 9,144 B
  free.
- 0.7.3: tamed wolves can sit/stand via L2/right-click (non-food;
  meat heals) and stay put while sitting. Sitting is stored in the unused pad
  byte of the existing 16-byte wolf record, so VOXS stays v23. Saplings grown
  into trees now log every WOOD/LEAVES cell (refusing to grow with fewer than
  128 free edit slots), fixing reloads that left only a stump, and decorating
  leaves decaying roll the same 1-in-20 sapling drop as manually broken leaves.
  Refreshed link has 8,248 B free.
- wip/edit-efficiency (pre-0.8.0, experimental): D+E+B+C+A from
  docs/EDIT-EFFICIENCY-BRIEF.md — line spare-bit validation covers bits 7..15 and
  the direct v22+ reader checks canonical record order; tree growth reserve is 40
  slots; `Edits::compact_blocks()` generalizes save/load coalescing to every block
  kind (AIR gate 2, other kinds gate 3, same 16x16x16 windows); diagonal ribbon
  records (line × thickness 2..16, marker 0x1) are VOXS v24, with old v1..v23
  loading, parallel diagonal lines and column-built thickness runs merging live,
  and compaction recognising existing box strips as ribbons; host tools
  `save-inspect` and `save-vacuum` operate on raw card images (incl. ribbons and
  VOXR regions). Edit/save helpers and cold UI modules were size-optimized
  (+~4.3 KB boot margin, ~10.9 KB heap free). F is held for after the rest of
  0.8.0. H (amortized replay): tried batching the
  edit apply in 512-cell per-frame batches, but holding the gen slot and
  chunk-unloaded state longer delayed dense chunks and reduced throughput, so
  the batching was reverted. Kept the safe part: sync_chunk scans only the 9x9
  home-chunk window instead of the whole dimension.
- Ore changes: sky islands use `SKY_ORE_VEINS` seeded from each land column's top
  (stone begins 3 blocks below the grass, spread over up to 8 layers) so all
  four ores generate in the thin floating slabs; normal-world coal tries went
  from 10 to 18 per chunk. PC mirrors both.
- Memory is still tight; the linker map is the source of truth for `.bss` and
  `.boot` headroom.

- 0.9.0 work: demo recording/playback (`docs/DEMO-SYSTEM.md`): pure codec/header/
  budget/visited core in `game/src/demo.rs`, PS1 glue in `game/src/demo_run.rs`,
  `save::BUF` + idle `JOB` scratch reuse, packed-edit pruning in `edits.rs`,
  hidden `VXDM` v1 card files `BESLES-00000VXDEMO01..99`, Triangle DEMOS menu,
  CD `DEMO1..8.VXD` boot scan and title-song-end attract (pool includes valid
  card demos checked when the choice is made), jukebox side-table,
  recording guards/stop/block-budget screens, and full playback sandboxing.
  `tools/voxide-tools` gained `make-demo` (snapshot+tape -> `.VXD`, optional
  card image) and `validate_payload`; `assets/demos/DEMO1.VXD..DEMO8.VXD` (one
  recorded demo per original example world) are packaged by `make pack`. VOXS
  stays v24. Snow now spreads to open dirt like grass (5/20,
  grass priority). Closing a menu no longer leaks Circle/Cross/Start/Square into
  the world on the closing poll (menu-owned latch through release). Release
  codegen moved to `opt-level = 2`; refreshed PGO layout leaves 37,384 B free
  in the shipping link (unprofiled off build has more). Gate checks cover card
  demo play/cancel/natural end/no second attract, delete, record-save-play, and
  card fixtures stay unchanged during playback. Sign read/edit UI frames are
  recorded with `sim_n = 0` and replayed inside the modal during playback
  (in-RAM only, no card write); any real button or stick input exits the demo,
  including from a sign modal. Older demos without the modal-frames flag skip
  sign UI rather than stalling. Modal close buttons stay latched through
  release so they do not leak into the world or re-open pause.
  Initial HIDE HUD/GOD/flight cheats are stored in VXDM header flags (mode
  flags stay in VOXS) and restored on recording start and playback; the CHEATS
  page is locked while recording to avoid unrecorded state changes.
  Also fixed two 0.8.0 console bugs: closing a menu no longer leaks its button
  (Circle sneak, Cross jump, Start, Square) into the world until release; looking straight up sends the
  sky horizon off-view instead of pinning it at mid-screen (no ground haze
  over the lower half, no sun/moon clipping) and stops `project_dir` culling
  overhead clouds by absolute depth.
- 0.9.0 remaining features: colored wool (15 new kinds 107..121 using 15
  extra material rows and CLUT rows at VRAM x=640..655/y=256..270, appended to
  TAB_BLOCKS/PLACEABLE/creative catalogue, 15 craft-table recipes from existing
  colored materials) and placing a block over a dropped item now lifts the drop
  to the placed block's top surface. Follow-up fixed creative mode: normal
  creative stays virtual (no stock on mode switch/load/new world), while a demo
  recording materialises the catalogue into its snapshot with VOXS flag bit 5
  and restores the pre-recording INV when the take ends (flag bit 5, not a
  format bump, marks materialised demo snapshots; old saves load virtual).
  PGO layout refreshed; shipping link has 13,992 B free RAM.
- Boot intro updated to `PCSLOGO2001.sb3`: new white vector logo texture
  (247x51) with fade-in/zoom/hold/fade-out on black over 4.07 s; the new
  non-copyrighted `Purring Cat Studios` 3.24 s MP3 is cooked to
  `assets/intro/INTRO.XA` (tracked/committed now), replacing the old
  9.53 s cat-face/Petscop-soundtrack intro. `INTRO.json` updated with the new
  manifest; AGENTS/README/release notes no longer treat INTRO.XA as local-only.
- Demo layout freeze: VXDM header byte 42 stores a layout revision byte
  (old v2 demos byte 0 map to revision 0); `game/src/layoutfile.rs` defines
  fixed 2672-byte `LAYOUT<n>.DAT` descriptors (creative inventory tabs and
  order, furnace list, crafting recipes/tabs/labels), `assets/layouts/LAYOUT0.*`
  freeze the 0.9.0 tables, `convert-layout` + `make layout-check` maintain
  them, and `game/src/layout.rs` reads only the demo's revision from the disc
  into `save::JOB` scratch (requiring the game disc for recording and all demo
  playback; card demo playback and title attract now also require the disc).
  `inv.rs`/`craft.rs`/main read the active revision instead of hard-coded
  tables.
- Intro logo data compacted to a 1-bpp row mask + RLE (734 B vs 1797 B) with
  upload-time expansion to 4bpp; saves boot-only space without changing the
  rendered logo.
- Title `ATTRACT MODE` button: fifth title row below CREDITS starts continuous
  demo attract; natural demo ends reset session and load the next card/CD demo
  directly (no title between), while real pad input or failure returns to
  title. `TITLE_ATTRACT` carries the request; title notices moved below the
  fifth button. Verified with a gate journey through two back-to-back CD demos
  and a real Start press returning to the title.
- Music 0% attract fix: title picks at volume 0 track `silent_title` and wait
  `ms_to_vblanks(length_ms(track))` before setting `title_ended` and starting
  the normal post-song game delay, so title attract still runs with MUSIC 0%;
  muting a playing title piece uses its remaining duration, and unmuting while
  the silent timer is pending starts a real title piece. World 0% behavior and
  receipts are unchanged.
- 0.8.0 work (unreleased): Sky Islands world type (floating grass/dirt/stone
  archipelago, deterministic noise shared PS1/PC, spawn search and void
  fall/respawn; mode flag bit 3), persistent time-of-day lock (mode flag bit
  4; PS1 LOCK TIME cheat / PC L key), and HUD-hide cheat (runtime toggle; PS1
  HIDE HUD row / PC F1). Sky salt 0x3D42 gives seed 0 a compact showcase
  archipelago; `pc/examples/sky_citadel.rs` builds the updated Sky Citadel
  example save (349 edits, 11,357 cells, 2,599 B payload, 1 card block).
  Format stays VOXS v24 with spare mode-flag bits; old saves still load.
