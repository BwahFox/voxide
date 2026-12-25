# VoXide Deluxe 1.0.0 vs stock VoXide 0.4.5

This is the aggregate changelog of everything in **VoXide Deluxe 1.0.0**
(`v1.0.0`, commit `1790ac0`) that differs from upstream stock **VoXide 0.4.5**
(`EBonura/voxide` `main` at `589bad0`). Stock 0.4.5 is an ancestor of the
Deluxe branch (195 commits), so this covers the Deluxe 0.5.0–1.0.0 work rather
than upstream 0.4.5 changes.

Stock 0.4.5 features (doors, beds, levers, redstone, torch light, pistons,
ladders, bows, TNT/fire, basic mobs, dimensions, etc.) are unchanged except
where listed below.

## Identity, boot and release

- Renamed the project to **VoXide Deluxe**; version 1.0.0; repository moved to
  `BwahFox/voxide-deluxe`; release workflow is PS1-only when `pc/` is absent
  (the PC port is deferred on the separate `pc-port` branch and is not part of
  the PS1 1.0.0 release).
- Replaced the old boot intro with an adaptation of `PCSLOGO2001.sb3`: white
  **Purring Cat Studios** logo with fade-in/zoom/hold/fade-out (4.07 s), synced
  to the tracked non-copyrighted `INTRO.XA` soundtrack; the Bonnie Studios
  splash follows. Intro logo data is a 1-bit RLE mask expanded on upload.
- Title splash text now ripples letter-by-letter (Sonic 3D Blast style), has 23
  extra splash lines, wraps long lines, and starts title music immediately
  instead of waiting 1–30 seconds.
- Title screen row structure changed to PLAY GAME / CONTROLS / SETTINGS /
  CREDITS / ATTRACT MODE; title warnings centered below the menu; added
  continuous `ATTRACT MODE` loop and fixed title attract at MUSIC 0%.
- Added release/build tooling: `build.sh`, `.github/workflows/release.yml`,
  `AGENTS.md`, `NOTES.md`, `CLAUDE.md`, expanded docs and host checks.
- Updated the pinned PSoXide SDK to `BwahFox/PSoXide` (December SDK fork);
  `opt-level = 2` for release builds; refreshed PGO layout and RAM/boot-overlay
  gates through 1.0.0.

## Worlds, menus and settings

- Named **99 world save slots** (`BESLES-00000VOXIDE01..99`, title
  `VOXIDE DELUXE`), replacing the single-save flow; unified WORLDS screen via
  PLAY GAME; named saves, world creation screen with name, manual seed, world
  size (Endless / 128×128), world type (Normal / Flat / Sky Islands), difficulty
  (Normal / Peaceful), game mode (Survival / Creative), and last-used world.
- World list shows mode, type, difficulty, day, edits, dimension, blocks and
  free card space; draws `READING THE MEMORY CARD IN SLOT 1...` before card
  scans.
- **World copy/backup**: Select on a saved world copies its card save and icon
  into the first free slot after exact free-space preflight; source is only
  read; reports `COPIED`, `MEMORY CARD FULL`, `COPY FAILED`, or `SPLIT WORLD`.
- Unsaved-change guard when loading another world/leaving with pending edits;
  death point shown on the death screen and repeated briefly on respawn;
  `TO DEATH POINT`, `UNSTUCK`, `LOCK TIME`, `HIDE HUD` cheats; building-kit
  cheat/creative options expanded.
- Pause/Options additions: separate **LOOK SPEED X/Y**, **VIEW BOBBING**,
  **SHOW COORDINATES**, **UI SAFE AREA**, **TOGGLE SPRINT**, **TOGGLE SNEAK**,
  and persisted settings flags. Existing settings card format stays compatible.
- `RESET CHUNK...` lists loaded edited chunks, supports multi-select with
  Square, **protects chunks** with Triangle (`[P]`), skips protected chunks,
  and uses its own `RESETTING CHUNK` loading screen. Portal chunks are
  auto-protected on dimension travel.
- Replaced the finite multi-region world experiment with the endless streaming
  world as the supported mode (the legacy split-region save path remains
  readable); removed the old 5×5×6 spawn/arrival carve.
- New world options and mode flags are saved in VOXS; old saves read missing
  flags as Normal/Survival/Peaceful defaults.

## World generation, blocks and environment

- **Sky Islands** world type: deterministic floating grass/dirt/stone
  archipelago with open sky; spawn search selects an open flat-topped island;
  falling below the world voids/respawns; island-specific ore generation and
  increased coal veins (18 tries/chunk in normal worlds, up from 10).
- Grass now spreads onto adjacent open dirt using a full 3×3×3 neighbourhood
  (5/20 chance once per minute), logging edits and stopping when the edit store
  is full.
- Snow spreads onto open dirt like grass (5/20, grass wins on ties).
- Lighter generated meadow foliage (about 12% of grass columns, down from 32%).
- Breaking a block pops off foliage above it (tall grass, flowers, saplings);
  tall grass still rolls its 1-in-8 seed drop.
- Decaying leaves roll the same 1-in-20 sapling drop as hand-broken leaves
  (decorating leaves only).
- Saplings growing into trees log every WOOD and LEAVES cell as edits and
  reserve 40 edit slots (down from 128), so full trees survive save/load.
- Leaves no longer decay just because their trunk is in an adjacent unloaded
  chunk.
- Flowing water and lava no longer overwrite solid blocks sideways; only
  air/plants or weaker flow of the same fluid are replaced.
- Fixed sink-sand texture underflow in debug builds.
- **Colored wool**: all 16 wool colors (orange through black added as kinds
  107–121), reusing the wool tile with extra CLUT rows; placed/rendered/dropped
  and creative-catalogued; 15 crafting-table dye recipes using existing
  materials.
- **Signs**: craftable (6 planks + 1 stick → 3), four-line 16-character text
  editor on placement, L2 read popup, up to 16 saved per world.
- **Jukebox**: craftable (8 planks + diamond), plays built-in soundtrack or
  audio-CD tracks with ONCE / LOOP / ALL modes, Triangle to stop; disc checks
  and missing/stalled-stream `REINSERT GAME DISC` recovery.
- **Boats, minecarts and rails**: craftable (BOAT 5 planks; MINECART 5 iron;
  RAIL 6 iron + 1 stick → 16), creative catalogue/recipe layout revision 1,
  dedicated inventory/hotbar icons, water steering/wake particles for boats
  (1.5× sprinting speed), connected-rail minecart driving with automatic
  cornering, launch impulse, 2× sprinting top speed, and a compact VOXS v25
  vehicle save tail.
- **Colored wool / vehicles / signs / jukebox** entries appended without
  shifting existing creative catalogue positions where compatibility required;
  frozen layout files preserve old demos.

## Inventory, items, survival and controls

- **Slot inventory overhaul (VOXS v25)**: real 36-slot inventory (9 hotbar + 27
  storage), 4 armor slots, real off-hand stack, per-stack tool/armor durability,
  real tool items, 27-slot chests, furnace input/fuel/output slots, rebuilt
  STORAGE/PLAYER/container screens, stack splitting/quick-move/carrying,
  overflow drops, and legacy v23/v24 migration.
- Off-hand is fully functional: real stack, L1+R1 swap hands, off-hand torch
  light, L2 fallback placement of off-hand blocks/torches while holding a
  tool, and pickups/received items now top up an existing matching non-empty
  off-hand stack before hotbar/storage (an empty off-hand is still not
  auto-filled).
- All pre-existing tools/armor now exist as real items with durability; held
  tools determine mining/combat behavior; death unequips worn armor into the
  pack and any overflow drops on the ground; items that do not fit a full pack
  drop on the ground instead of vanishing.
- Food is now manual-only: hold L2/use to eat bread, meat, or fish; automatic
  hunger eating removed. Fishing now yields a real `RAW_FISH` item (2 hunger /
  0.4 saturation); legacy `food_items` remains readable.
- New controls/feedback: pick-block on R3, Select drops one item (hold briefly
  to drop the stack), hotbar sort on L3, hold-Triangle repeats chest/furnace
  quick-move, durability warnings at ~10%/2 uses, furnace headings show
  smelting item/fuel/progress, fence collision columns are two blocks tall,
  and the CHUNK cx,cz label appears above the HUD.
- Auto step-up: grounded walking players climb slabs/stairs without jumping;
  stair-edge landing no longer bounces.
- `Triangle` UI badges use `/\` instead of `T`/`TRI`; inventory/creative screens
  show the highlighted item's name below the grid.
- Manual `L2` eating/fishing/offhand behavior is shared with legacy demos via
  `legacy.rs`; old demos replay with the old count inventory/global tools.

## Mobs, models and rendering

- Species-specific PS1 box models/textures for every mob: creeper/sapper with
  four short legs + tall trunk/head and swelling/charging flash; chickens with
  legs/wings/beak/wattle and widened pick box; spiders with two body segments
  and eight legs; flyers with spread wings (Wailer wider); wolves with
  textured muzzle/ears/tail and a sitting loaf pose; cows with horns; sheep
  wool cap; pigs/cows/sheep retain textured face/tile snouts; zombies/skeletons/
  villagers/wraiths/embers/charred skeletons/dragon updated.
- Walk/trot cycles, swinging arms, hurt/attack/death flashes, creeper swell,
  dragon wing beats, ground shadows and bob/spin animations.
- Dropped items are now textured camera-facing bobbing/spinning item sprites
  (block, tool, wool and armor icons with tint/day-night lighting) sharing the
  plant quad pool; pickup plays a soft pitched pop instead of a generic blip.
- Dense-crop plant rendering: plant/shape quad pool increased 192→256 and
  per-chunk plant/shape entries 128→192; adaptive far plant radius now scales
  down quickly on dense fields (cross plants get their own 192-quad budget,
  shape/drop quads excluded) and grows back slowly after hysteresis so plants
  do not vanish or flicker; render distance and two-quad distance unchanged.
- Near-shell lighting matches the greedy mesh (per-column sky top, torches and
  local lava/fire/lumistone emitters); holding a torch dynamically brightens
  only; fixed dark near-shell/held-torch lighting bugs.
- Sky-horizon fix: looking straight up keeps the sky dome clean (no horizon
  haze/sun-moon clipping); clouds no longer near-culled incorrectly.
- Loading screens: brightness overlay no longer accumulates/fades the backdrop
  at non-default BRIGHTNESS; `RESET CHUNK` screen fixed; loading screen draws
  before save load/dimension rebuild.
- Tamed wolves can be told to sit/stand with L2/right-click + non-food item;
  sitting state saved in the existing wolf record byte.
- Fixed stale `vehicle.rs` non-negative coordinate guard so boats move in
  negative world coordinates; added dedicated BOAT/MINECART/RAIL tile icons.

## Edit store, saves, card and compatibility

- **VOXS save format moved from stock v13 to v25**:
  - v13: chunk-grouped 4,096-edit records (stock).
  - v14/15 unreleased proof versions (rejected by readers).
  - v16 legacy split-region `VOXR` support.
  - v17 8-byte world display name.
  - v18 mode flags (creative/flat/peaceful/Sky Islands/time lock).
  - v19 sign section.
  - v20 protected-chunk flag.
  - v21 packed chunk-local box records (single/runs/boxes).
  - v22 world-coordinate box records (cross-chunk boxes stay one record;
    old local boxes merge on load).
  - v23 diagonal line records (10 canonical directions, marker 0xF).
  - v24 diagonal ribbon records (thickness 2–16, marker 0x1).
  - v25 real slot inventory, chest slots, and vehicle tail after signs.
- Fixed chunk-sync/generation edit matching: edits matching regenerated terrain
  are dropped; AIR and then all-kind edit records are coalesced in overlapping
  16×16×16 windows at save/load when strictly smaller; line/box/ribbon
  validation rejects spare bits and out-of-order direct reads.
- Loading large packed saves is fast again: direct append path for canonical
  v22+ records and no duplicate edit replay/remesh; streaming edit sync scans
  only the local 9×9 home-chunk window.
- Fixed false `WORLD EDIT LIMIT` when overwriting inside boxes/lines; fixed
  double-door facing/hinge pairing; protected chunks skip RESET CHUNK.
- **Card handling**: shared memory-card reader between settings/world loads;
  exact block-space preflight for saves (including region growth);
  full-card saves leave the old save intact and report `MEMORY CARD FULL`;
  blank card format confirmation/card-changed handling; in-place replacement
  with staged CardJob; grass-block save icon; removed old white card UI box.
- **Save conversion policy**: from v25 onward only v23/v24/v25 are read (v24
  and v23 convert on load); older saves via 0.9.1 guide in
  `docs/SAVE-CONVERSION.md` (automatic host converter planned post-1.0).
- **Demos**: full PS1 demo system — record from pause (`Start > RECORD DEMO`)
  with 1–4 block card budget, hidden `BESLES-00000VXDEMO01..99` files, VXDM v2
  semantic stick/event-RLE input + sim-tick RLE + optional jukebox table +
  pruned VOXS snapshot; deterministic entity/RNG/menu state sync; playback
  sandbox (no card writes/exit), sign modal replay, real input cancel;
  card DEMOS list via Triangle; title-song-end CD demo pool and ATTRACT MODE
  continuous loop; 8 packaged `DEMO1.VXD..DEMO8.VXD` (one per example world,
  DEMO1–6/8 v25/layout 1; DEMO7 Greenvale legacy v24/layout 0); frozen
  `LAYOUT0.DAT`/`LAYOUT1.DAT` revisions loaded from disc; `demo-convert`,
  `make-demo`, `convert-layout`, `save-inspect`, `save-vacuum` tools.
- Fixed post-demo-save freeze: saving/discarding a demo or resolving a full
  buffer realigns the fixed game clock after the blocking save modal, so card
  save time is no longer replayed as a simulation catch-up burst.
- Replaced old card save format with VOXS v25 rolling compatibility; host
  tools accept v25/v24/v23 and legacy split-region files.

## Audio and music

- Soundtrack expanded from 4 Mulula VGM Loops pieces to **11 pieces**, adding
  seven CC0 OpenGameArt tracks (Cave Theme, Lost in the meadows, Bleeding Out,
  From Here to Where?, Crystal Cave, Dreams of a Silver Tower, Mysterious
  Ambience); short tracks play twice; updated credits card.
- First world piece now waits the same 10–20 minute gap used between pieces;
  title music starts immediately; title attract works at MUSIC 0%; missing/
  stalled XA stream shows `REINSERT GAME DISC` and retries.
- Jukebox/CD player adds built-in soundtrack and audio-CD playback with
  ONCE/LOOP/ALL, disc-state checks, and CD demo attract integration.
- New sound cues: intro soundtrack, pickups, boat splash/wake, door/vehicle/
  furnace/UI blips; sound-effect/volume settings preserved.
- `psx-sfx` / XA handling updated through the pinned fork SDK; weather/thunder
  ADPCM and rain sounds remain compatible.

## Tooling, tests, docs and hardware validation

- New host save tools: `save-inspect`, `save-vacuum`, `make-demo`,
  `demo-convert`, `convert-layout`; v25 chest/vehicle parsing; split-region
  support; `voxide-tools` tests.
- New PS1 gate journeys for slot inventory, chests, furnaces, saves, cards,
  settings, demos/attract, blocks, torch lab, music, smoke and hardware-style
  screens; refreshed goldens; all 45 no-hardware gate journeys pass.
- Added `hwtest` feature (`game/src/hwtest.rs`): real-console test disc with
  QR-payload progress/results for TIMER, DISC, PAD, CARD, WORLD and DEMO;
  verified on real PS1 (card write/read/delete, world/demo saves, disc scan,
  VBlank, off-centre DualShock calibration); never shipped.
- Added model viewer for PS1 cuboid mobs/held blocks; loop-mixer updates;
  host tests for edits, demos, inventory, layout and settings.
- Added `docs/1.0-ROADMAP.md`, `docs/ALPHA-AUDIT.md`, `docs/DEMO-SYSTEM.md`,
  `docs/SLOT-INVENTORY.md`, `docs/SAVE-CONVERSION.md`, `docs/QUIT-TO-TITLE.md`,
  `docs/EDIT-BOXES.md`, `docs/PC-PARITY.md`, and AGENTS/NOTES/CLAUDE docs.
- PS1 shipping link at 1.0.0: **17,416 B free RAM**, **7,336 B boot-overlay
  headroom**; release build uses `opt-level = 2`; PGO layout refreshed; cold
  helpers size-optimized; cache/inline/stack/no64 gates pass.
- PC port: stock 0.4.5 had no PC target; Deluxe PC work (shared slot model,
  VOXS v25, mob models/animations, intro, gamepad, scaling, 30 FPS cap,
  world-box edit store, map editor) lives on the deferred `pc-port` branch and
  is intentionally **not** part of the PS1-only 1.0.0 release. `release.yml`
  skips PC build/package steps when `pc/` is absent.
