# VoXide Deluxe — PC port

Native desktop port of VoXide Deluxe, kept on the `pc-port` branch. It shares
the PS1 world format, terrain generator, save payloads and gameplay rules,
including the 1.1.1 fixes, 1.1.0 sloped-rail/minecart/boat systems, VOXS v26
saves and layout revision 1, VXDM demo recording/playback and continuous attract mode,
per-demo `LAYOUT<n>.DAT` loading, shared mob face/body textures and first-person
held-item/sky rendering. Remaining polish is tracked in `docs/PC-PARITY.md`.

The crate is a standalone Rust workspace (`voxide-pc`) driven by a 320×240
software renderer and SDL2 for windowing, input and sound.

## Build and run

Requirements:

- Rust (stable or the repo's pinned nightly) and Cargo
- SDL2 and SDL2_mixer development libraries (`sdl2`, `sdl2_mixer` on Arch,
  `libsdl2-dev` / `libsdl2-mixer-dev` on Debian/Ubuntu)
- `make psoxide` once, so the shared SDK crates are present under `.psoxide/`

From the repository root:

```bash
make psoxide     # import the SDK crates (only needed once)
make pc          # release build -> pc/target/release/voxide-pc
make pc-test     # unit + CLI tests
make pc-run      # build and run
```

Or directly:

```bash
cd pc
cargo run --release
cargo test
```

## Memory card and saves

The PC port reads and writes the **exact PS1 memory-card format**, so a save
made on either version can be copied to the other:

- Card image: raw 128 KiB `.mcd`/`.mcr` with the standard PS1 BIOS filesystem
  and PMC1 file headers. Copy it to/from a PlayStation memory card image (or
  use a tool that reads `.mcd`/`.mcr` images).
- World files: `BESLES-00000VOXIDE01` .. `BESLES-00000VOXIDE99`, title
  `VOXIDE DELUXE`.
- Settings file: `BESLES-00000VOXSET1`, title `Voxide Deluxe`.
- Payload: `VOXS` version 26, byte-for-byte the same layout as
  `game/src/save.rs`. Versions 24, 25 and 26 are read (the rolling two-format
  window matches PS1; v23 and older convert through `docs/SAVE-CONVERSION.md`).
  New saves write the v26 slot-inventory player, 27-slot chest records, signs
  and the vehicle tail (boats/minecarts) via the shared `inventory.rs` model and
  `vehicle.rs` layout, and the PC runtime uses the same 36-slot pack, armor
  slots, off-hand stack, held tools with per-stack durability, chests and
  vehicles as PS1.

Default card path, in order:

1. `--card PATH` or `$VOXIDE_CARD`
2. `$XDG_DATA_HOME/voxide-pc/memorycard.mcd`
3. `~/.local/share/voxide-pc/memorycard.mcd`

A missing or blank card is formatted on the first confirmed save, matching the
PS1 behaviour (the first save asks for confirmation, the second formats).

## Playing

- `W A S D` move / strafe, Mouse look
- Left click attack a mob / mine a block (hold), right click use/place/open
  (hold to draw and release a bow), middle click pick block. Hold right click
  (or left trigger on a gamepad) with food in hand to eat it; food is never
  eaten automatically. Right-click a
  wild wolf with a bone to tame it; right-click a tamed wolf with a non-food
  item to toggle sit/follow (meat still heals)
- `Space` jump / swim / fly up, `Shift` sneak / fly down, `Ctrl` sprint
- `1`–`9` / `0` or mouse wheel hotbar, `Q` drop one item, `Shift+Q` drop the
  whole held stack, `R` sort the hotbar by name
- Boats and minecarts: right-click a boat item on water or a minecart item on a
  rail to place it; right-click near a boat/minecart to ride it and again to
  step off. While riding, `WASD`/sticks drive it; Shift/gamepad B also
  dismounts. Left-click a boat/minecart to break it back into its item. Rails
  craft from 6 iron ingots + 1 stick (16 rails); minecarts from 5 iron ingots;
  boats from 5 planks.
- `E` opens the slot inventory: `Tab` / `Shift+Tab` cycle pages (storage,
  player, recipe book, plus the sorted creative catalogue tabs in creative),
  `WASD`/arrows move the slot cursor, `Enter`/`Space` takes/places/swaps a
  stack, `X` takes half, `T` (or `Shift+Enter`) quick-moves a stack, `Q`
  drops the carried stack (or closes when empty), `Esc` closes and returns the
  carry. In chests and furnaces the cursor moves over the chest/furnace and
  pack grids; `Tab` no longer switches panes.
- In the inventory: `G` wear best armor, `U` remove armor, `V` select the next
  tool in the hotbar, `H` swap main hand/off-hand, `R` sort the hotbar; the
  off-hand torch lights the cave and a placeable off-hand block/torch falls
  back into the main hand while holding a tool or empty hand.
- The recipe book is the third inventory page: `W/S` recipe, `A/D` tab,
  `Enter` craft, `Shift+Enter` craft max, `C` filter recipes. PC recipes and
  creative tabs come from the shared frozen `LAYOUT1.DAT` revision.
- **Display**: the window auto-fits the monitor at an integer scale by
  default. `F11` toggles borderless fullscreen; `--scale N` (1..16, or `auto`)
  and `--fullscreen`/`--windowed` override at launch. OPTIONS uses the PS1
  paged tree; VIDEO SETTINGS has `WINDOW SCALE` and `FULLSCREEN` (saved in the
  settings profile), and STICK SETTINGS includes look/move deadzones. Rendering keeps
  the 4:3 logical frame aspect, pillarboxing ultrawide displays instead of
  stretching.
- Boot shows the Purring Cat Studios intro (skip with any key/click after the
  first frames, `--skip-intro` to bypass); `T` stop a jukebox track, `Esc`
  pause / back, `F3` debug overlay,
  `F1` hide the HUD, `L` toggle the time-of-day lock (saved in the world flags)
- Title screen: PLAY GAME opens the WORLDS list (CREATE NEW WORLD + saves),
  CONTROLS (two pages, `Tab` flips), SETTINGS, CREDITS and ATTRACT MODE, with
  the live spawn vista, title splashes and song-end demo attract matching PS1.
  World list shows mode, world type, difficulty, day, edits, dimension, health
  and version for the highlighted save, and opens on the last world used.
  `C` copies the selected save into the first free slot; `Delete` twice erases
  it; `T` opens the hidden DEMOS list (same card/icon rules as PS1's Select,
  Square and Triangle).
- Demo recording and playback: pausing in a world offers `RECORD DEMO`, which
  picks a 1..4 block card budget, clean-reloads the snapshot and records a
  VXDM v2 file on the card (`BESLES-00000VXDEMO01..99`, `VOXIDE DEMO`). Pause
  while recording to `STOP RECORDING...` and save or discard; SAVE WORLD,
  LOAD WORLD and SAVE AND QUIT ask to save/discard first. Playback from DEMOS
  or title attract/CD `assets/demos/DEMO<n>.VXD` replays the recorded semantic
  input with its frozen layout revision, records jukebox commands, blocks
  pause/card actions, and cancels on any real key/mouse/gamepad input.
- Loading a world with unsaved changes (or quitting to desktop) asks for a
  second Enter; options add LOOK SPEED Y, TOGGLE SPRINT/SNEAK and a 30 FPS CAP
  for smoother chunk streaming on slower machines. Fresh profiles default UI
  SAFE AREA to 90%.

Implemented on the PC port:

- The streaming chunk world, shared terrain generator and seed behaviour,
  Normal/Flat/Sky Islands overworld types, all three dimensions (Overworld,
  Inferno, Void), portals and return portals. Sky Islands is a deterministic
  archipelago of floating islands with a matching PS1 spawn search and a
  void fall/respawn.
- Block breaking/placing, shaped blocks (doors, beds, signs, stairs, slabs,
  fences, ladders, levers, torches, pistons), chests, furnaces, enchant table,
  jukebox, crafting recipes and food/potion use.
- Passive, hostile, Inferno and Void mobs with spawning, AI, melee and ranged
  combat, arrows and the bow, knockback, taming/feeding/breeding, sitting tamed
  wolves, villager trading, the Void dragon, XP, dropped item entities and particles.
- Fluids (water/lava flow, source and contact reactions), fire spread and
  burn-out, flint and steel, TNT fuses and ray-traced blast craters.
- Redstone dust, torches, levers, doors, pistons and TNT signals.
- Crops, saplings/trees, bone meal, fishing and bed sleeping with monster and
  day/night checks. Grown saplings record the whole trunk and canopy as edits
  so full trees survive save/load.
- Grass spreads to open dirt touching grass (including diagonals across slopes
  and steps), matching the PS1 grass growth rule; leaves decay slowly when no
  wood trunk remains nearby and roll the same 1-in-20 sapling drop as manually
  broken leaves.
- Fences block jumps for players, mobs and drops (two-block collision column).
- All 16 wool colors are placeable; colored wool uses the shared extra wool
  material rows and dye recipes from one white wool plus an existing colored
  material (magma paste, regen potion, glass, wheat, sapling, raw meat, stone,
  iron ingot, diamond ore, obsidian, clay, dirt, cactus, brick, coal ore).
  Placing a block over a dropped item pushes the drop up onto the block's top
  surface (and past solid blocks above it) instead of burying it.
- Flat and sloped rails (legacy state-0, NS/EW and four ramps), boats and
  minecarts: auto-shaped rails around height steps, port-matched carts with
  slope gravity/downhill momentum/auto-cornering/corner rider turn, boats with
  drag/wake particles, mount/dismount/break and item drops, rendered in 3D and
  saved in the VOXS v26 vehicle tail. PS1 saves (v26 sloped-rail fixtures and
  v25 rail worlds) load directly on PC.
- World copy/delete on the WORLDS/list screen with grass-block card icons.
- Dropped items render as textured, bobbing, spinning sprite quads; mobs
  reuse the shared PS1 face tiles, palette-tinted body-hide texture and
  distance leg LOD (pig, cow, sheep, chicken, zombie, skeleton, spider,
  sapper, wraith, ember, wailer, charred, villager, wolf). The first-person
  arm holds the selected block/item/tool/bow model; the sky draws the PS1
  horizon haze, square sun/moon, day/night stars, drifting cloud deck and
  sunset warmth; terrain top-surface lighting and menu tick parity match PS1
  (inventory/chest/furnace leave the world running).
- VXDM v2 demos: recording/playback, DEMOS list on the world list (`T`),
  `assets/demos/DEMO*.VXD` discovery, title-song-end attract, ATTRACT MODE
  chain, demo guards and per-demo `LAYOUT0.DAT`/`LAYOUT1.DAT` loading.
- Diagonal stair-step lines of one block (horizontal and 3D), and thickness
  2..16 diagonal ribbons (stair walls/ramps/decks), are one edit record each,
  saved in VOXS v26 (v24/v25 still load); adjacent same-wall doors share their
  facing and get mirrored hinge sides so they form real double doors (each leaf
  opens independently). Tall grass, flowers and saplings pop off when the block
  underneath them is broken, and generated meadow foliage is kept light to
  limit clearing edits.
- Weather (rain/thunder cycle, lightning, sky darkening), saved weather state,
  mob/wolf/dragon save state and day/night clock with persistent time-of-day
  lock (shared world flag).
- Soundtrack scheduling and the in-game jukebox, using the shared track table
  and decoding `assets/music/MUSIC<n>.XA` on demand (see below).

Not included on PC yet: the PS1 system-area logo/license screen and
optical-drive audio CD playback (the jukebox lists the built-in soundtrack
only; PC demos load from `assets/demos`). The inventory/chest/furnace screens
follow the PS1 slot layout and grammar, with keyboard controls laid over the
same actions; gamepad input and the shared frozen layout revision are live.

## Music

The soundtrack pieces live in `assets/music/MUSIC<n>.XA` (the PS1 CD-XA files
committed in the repository). On first use of a track the PC port decodes the
selected channel with the XA ADPCM reference decoder into a temporary WAV
(under the system temp directory) and streams it through SDL2_mixer. The
MUSIC volume slider controls music separately from SFX. Track timing, random
delays between pieces and the jukebox modes (`ONCE` / `LOOP` / `ALL`) follow the
shared `music_plan.rs` / `musicdata.rs` tables.

## Map editor

The crate also builds a native GUI map editor, `voxide-map-editor`, for making
VoXide maps without playing:

```bash
make pc-map-editor
pc/target/release/voxide-map-editor --card map.mcd --seed 0
```

The editor shows the world top-down using the game's block textures and edits
the same VOXS v26 edit list as the game, so saved maps load directly on PS1 or
PC. Save to a PS1 memory-card image with `Ctrl+S`; changes are stored as
seed + edits, exactly like a normal save.

Editor controls:

- Left click: apply the selected tool (drag to paint)
- Right click: lower/erase the top block
- Middle drag / `W A S D` / arrow keys: pan
- Mouse wheel: zoom around the cursor
- Sidebar: tools (`PAINT`, `RAISE`, `LOWER`, `REVERT`, `SPAWN`, `PICK`) and
  block palette
- `Ctrl+S` save world, `Ctrl+O` load a world from the card, `Ctrl+N` new world
- `Esc` close overlay / quit

Useful command-line options:

```bash
voxide-map-editor --card card.mcd --load-slot 1
voxide-map-editor --card card.mcd --seed 42 --flat --name "MY MAP"
voxide-map-editor --card card.mcd --seed 0 --paint 10,10,STONE --save
voxide-map-editor --shot preview.ppm --seed 0 --frames 2
```

`--paint X,Z,BLOCK` applies a surface edit before opening (repeatable) and
`--save` writes the card and exits, which makes scripted or batch map creation
possible too.

## CLI

```
voxide-pc [--card PATH] [play]
voxide-pc [--card PATH] [--scale N|auto] [--fullscreen|--windowed] [--skip-intro]
voxide-pc --card PATH --shot out.ppm --frames N [--new-world] [--seed N] [--flat] [--sky] [--load-slot N] [--demo N]

voxide-pc card new PATH                     create a formatted 128 KiB PS1 card
voxide-pc card list PATH                    list files on a PS1 card image
voxide-pc card extract PATH NAME OUT        extract a file payload from a card
voxide-pc card import PATH NAME FILE        write a file payload into a card

voxide-pc save inspect FILE                 inspect a .voxs/.mcd save
voxide-pc save extract-card CARD SLOT OUT   extract world slot (1..99)
voxide-pc save import-card CARD SLOT FILE   write a world payload into a card
voxide-pc save info                         print save format details
```

`--shot` is headless (SDL dummy drivers) and writes a PPM screenshot, which is
useful for automated smoke tests:

```bash
make pc
pc/target/release/voxide-pc --card /tmp/test.mcd --shot /tmp/shot.ppm \
    --new-world --seed 42 --frames 2
```

## How it stays in sync with the PS1 code

`pc/build.rs` copies the shared PS1 source files from `game/src/` into
`OUT_DIR` on every build and `include!`s them:

- `bstate.rs`, `mode.rs`, `inventory.rs`, `layoutfile.rs`, `introdata.rs`,
  `edits.rs`, `shape.rs`, `texdata.rs`, `tex.rs`, `units.rs`,
  `music_plan.rs`, `musicdata.rs`, `card_icon.rs`, `demo.rs`
- gameplay rule modules shared directly: `blast.rs`, `flame.rs`, `redstone.rs`,
  `mob.rs`, `sleep.rs`, `bow.rs`
- `vehicle.rs` is a host port of the PS1 vehicle fixed-point physics and VOXS
  v26 tail layout (`pc/src/vehicle.rs`), sharing `bstate.rs`/`shape.rs` rail
  states and shapes.

The generated copies strip MIPS-only `#[optimize]` attributes and inner doc
comments, and append a host-only texel accessor to `tex.rs`. The PS1 source
files are not modified for PC. Save serialization is implemented separately in
`pc/src/save.rs` against the same byte layout, and uses the same shared
`psx-mc` / `psx-settings` crates as the PS1 build for the card filesystem and
settings record.

Shared gameplay modules call the PS1 `crate::world` / `crate::sfx` / particle
API. `pc/src/shim.rs` provides a small single-threaded active-world facade
(installed for the duration of a simulation call) and queues side effects
(sounds, particles, explosion requests) for the PC game loop. `pc/src/sim.rs`
owns the host-side world simulation state (fluid queue, fire pool, redstone
net, weather, crops, particles, drops and blast application); `pc/src/tnt.rs`
implements primed TNT on top of the shared `blast.rs` math; `pc/src/music.rs`
and `pc/src/xa.rs` implement soundtrack scheduling and XA decoding.
