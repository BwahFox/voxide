# Native PC port: true-port architecture and parity

Status: the PC port is now a **true native port of the PS1 game source**
(`pc-port`, unreleased after 1.1.1). The earlier parallel `pc/src/game.rs`
reimplementation and its duplicate gameplay/UI/demo/audio modules have been
retired; the `voxide-pc` binary runs the actual `game/src/main.rs` and every
game module through a host platform layer.

## Definition of parity

PC runs the same game code, data tables, save format, demo format, demo
recorder/playback, UI screens, intro, world generator, mob AI and simulation
rules as the PS1 build. Platform differences are limited to the layers a
console cannot share with a desktop computer:

- No Sony PlayStation license/system-area screen in public PC builds.
- No optical drive or audio-CD swapping; the game disc is a virtual disc built
  from the repository's cooked assets (root files, `WORLD.PAK` SFX chunk,
  `MUSIC<n>.XA`, `INTRO.XA`, `DEMO<n>.VXD`, `LAYOUT<n>.DAT`). The built-in
  soundtrack and jukebox work through the host audio path.
- Presentation is a native window (or headless PPM capture) showing the PS1
  GPU's VRAM output. PC-exclusive enhancements render the PS1 command stream
  at a higher internal resolution (default 2x = 640x480; `--res 1..4` up to
  1280x960), with optional PGXP-style geometry correction (subpixel vertices
  from a high-precision GTE projection side channel + perspective-correct
  affine-texture fix) and bilinear texture filtering (`--texture-filter`).
  Widescreen is a real 426x240 16:9 framebuffer with wider horizontal FOV and
  centred 320x240 UI, not a stretched 4:3 image. The faithful 320x240
  affine/integer PS1 path remains selectable (`--native-res` or
  `--res 1 --no-geometry-correction --no-texture-filter`). Integer window
  scaling/fullscreen and 4:3 pillarboxing are host window features.
- PS1 pad input is mapped to PC keyboard/mouse and SDL gamepads; the game
  itself only sees `psx_pad::PadState` as on a console except for PC-only
  extensions: uncapped direct mouse look for live play (the PS1 stick path is
  kept while recording/playing demos so takes stay reproducible) and a
  software mouse cursor for menu/inventory hover, click and wheel navigation.
  A scripted pad/mouse tape (`--script`) provides deterministic input for AI
  experiments and tests.
- Structured agent I/O (`--agent-listen ADDR`): a non-blocking TCP JSON-lines
  server publishes the game's player/inventory/menu state and steps frames
  deterministically with pad/mouse actions, so agents can play/observe without
  screenshots.
- The map editor and card/save CLI utilities remain PC-only extras.

## Architecture: one game, a host platform layer

```
game/src/main.rs + all game modules  (unchanged PS1 game source)
        │ compiled directly as the host library `voxide-game`
        ▼
PS1 SDK crates (psx-gpu, psx-vram, psx-font, psx-display, psx-pad,
                psx-sfx, psx-mc, psx-settings, psx-splash, psx-fx,
                psx-math, psx-hw, psx-gte, psx-gte-core, psx-tick, ...)
        │ hardware-facing calls keep their normal `psx_io::*` / `psx_rt::*` names
        ▼
host platform shims (`pc/host/psx-io`, `pc/host/psx-rt`, `pc/host/psx-spu`,
                     `pc/host/psx-pack`, `pc/host/voxide-ps1-gpu`)
        │
        ▼
`voxide-host`: VBlank clock, SDL window/input, screenshots, virtual disc,
               128 KiB memory-card image, SDL2_mixer audio
```

### Shared game source, not a copy

- `pc/host/voxide-game/Cargo.toml` declares `[lib] path = "../../../game/src/main.rs"`,
  so the game crate is compiled from the PS1 tree as a host library. Every
  `mod` resolves to the real `game/src/*.rs`; `include_bytes!` reads the real
  `assets/layouts/LAYOUT1.DAT`.
- Game-source changes for the host are all
  `#[cfg(not(target_arch = "mips"))]` hooks and compile out completely on the
  PS1 build: `pub fn main` with `no_mangle` kept only on MIPS, host-only
  startup actions (`--new-world`, `--load-slot`, `--demo`), `--skip-intro`,
  direct mouse look, mouse UI hover helpers in the menu modules, and the
  structured agent snapshot publisher.
- Pure SDK crates are used directly from `.psoxide`. Hardware-facing SDK
  crates are thin wrapper packages in `pc/host/` whose `[lib] path` points at
  the `.psoxide` source and whose dependencies point at the host shims, so the
  PS1 driver code (GPU packet builders, VRAM layout/font uploads, pad/card
  drivers, save filesystem, settings profile) is not duplicated.
- `psx-spu` and `psx-pack` are generated from their `.psoxide` sources by
  build scripts: `psx-spu`'s raw MMIO register helpers are redirected to the
  host SPU register/RAM model; `psx-pack`'s MIPS-only cfg gates on the
  `find_entry`/chunk loaders are removed so the same pack parser and sector
  reader run on the host.

### Host platform crates (`pc/host/`)

- **`psx-io`** — replaces the raw-MMIO `psx-io` API:
  - GPU: every GP0/GP1 word is fed to the vendored CPU PS1 GPU rasterizer;
    `GP1(05h)` display-start writes present the VRAM image to the host window
    or headless capture.
  - DMA: GPU linked-list walks read the game's real ordering tables and packet
    chains synchronously (including `DRAW_DONE`/scratch writes); block/manual
    transfers copy words into the GPU/SPU.
  - SPU: 512 KiB SPU RAM and register file; ADPCM sample uploads over DMA or
    PIO and key-on voice decoding feed the host mixer.
  - CD/ISO: the virtual disc serves cooked root assets and a synthesized
    `WORLD.PAK` SFX chunk; `SectorReader`, `iso::find_in_root` and the XA
    player/timeline match the game's expectations.
  - SIO0: a byte-level DualShock 1 + 128 KiB memory-card model speaking the
    same wire protocol as `psx-pad` and `psx-mc`, with card writes persisted
    to the `.mcd` file.
  - Timers/IRQ: root counters and interrupt-mask stubs for the game clock.
- **`psx-rt`** — VBlank/wall-clock interrupts, synchronous `Presenter` (real
  OT chain submission + display flip + pacing), debug tty to stdout, and a
  no-op `ScratchpadStack` (the console's 1 KiB scratchpad has no host
  counterpart).
- **`voxide-ps1-gpu`** — PS1 GPU command decoder/VRAM rasterizer vendored from
  PSoXide-emulator's `emulator-core` GPU (GPL-2.0-or-later), with save-state
  serde and timing diagnostics removed.
- **`voxide-host`** — platform services shared by the shims:
  `Instant`-based 60 Hz VBlank clock (scalable with `--speed`), SDL2 window,
  keyboard/mouse/gamepad mapping, direct mouse look + mouse-look stick
  fallback for demos, absolute mouse UI cursor and scripted mouse tape,
  headless PPM screenshots, virtual disc registry, memory-card image
  persistence, SDL2_mixer playback of decoded SPU SFX and XA music, and the
  TCP agent I/O server.
- **`voxide-ps1-gpu`** — also contains the optional enhanced rasterizer
  (`src/gpu/enhanced.rs`): scaled 15-bit framebuffer mirror of the VRAM screen
  region, top-left-rule coverage, perspective-correct UVs, optional bilinear
  sampling; disabled for the faithful PS1 path. The vendored PS1 span loops
  stay untouched.
- **`voxide-pgxp`** — high-precision projected-vertex cache keyed by integer
  GTE SXY with a small sealed-corner tolerance and camera depth.
- **`psx-gte`** (`pc/host/psx-gte`, package `voxide-psx-gte`) — host wrapper
  that compiles the `.psoxide` `psx-gte` sources against our `host.rs`; the
  shim records exact GTE state results and high-precision RTPS/RTPT
  projections for `voxide-pgxp` while keeping the bit-exact software GTE.
- **`voxide-agent`** — `no_std` snapshot types shared by the game and the host
  agent server.
- **`voxide-native`** — CLI parsing and entry point used by both
  `voxide-native` and `voxide-pc`.

### PC-exclusive enhancements

- **Increased resolution**: default internal scale 2 (640x480), `--res N`
  (1..=4, up to 1280x960). The enhanced path rasterizes the same GP0 commands
  into a scaled 15-bit mirror of the VRAM screen region while VRAM remains the
  native 1 MiB texture store. Fills/uploads/VRAM copies are mirrored so
  loading frames and clears stay coherent. `--texture-filter` enables bilinear
  enhanced texture sampling.
- **Geometry correction**: default on, `--no-geometry-correction` disables.
  The host GTE wrapper records a floating-point screen position + camera
  depth for every RTPS/RTPT alongside the exact integer SXY, and groups each
  RTPT+RTPS corner batch as a complete quad. The enhanced rasterizer matches
  quads collectively (tolerating the game's 3 px T-junction seal, without
  ambiguous single-vertex SXY collisions), renders triangles from those true
  float positions instead of the PS1's fixed-point screen registers, and
  interpolates texture UVs perspective-correctly using homogeneous 1/z depth
  (the standard modern GPU/Minecraft perspective model; the PS1 affine warp
  fix is part of this geometry-correction path). Software-projected
  clipped/near-block/hand vertices publish float positions + depth too, so
  angled walls and close faces stay perspective-correct. Pure 2D HUD/menu/
  logo quads stay screen-space. The enhanced rasterizer is a CPU scanline
  fast path (incremental edge/UV/tint interpolation, precomputed tint dither
  LUTs, specialized 4bpp sampling) parallelised over horizontal row chunks
  with a persistent worker pool; SDL2's accelerated renderer uploads and
  presents the completed framebuffer through the GPU. 1280x960/960p and
  widescreen 4x stay at the 60 Hz cap on multi-core CPUs. `--native-res`
  selects the exact PS1 path.
- **Mouse UI**: in menus/inventory a software cursor (captured in headless
  screenshots too) hovers slots/rows/buttons; left click acts as Cross, right
  click acts as Square in slot grids or Circle/Back in option menus, wheel
  pages lists/tabs. `--no-mouse-ui` disables it.
- **F2 PC settings overlay**: host-rendered menu pausing the game while open,
  with VIDEO (internal resolution, texture filter, geometry correction,
  true widescreen 16:9, window scale, fullscreen, render frame-rate cap),
  CONTROLS (mouse sensitivity, mouse UI, flick look, reset bindings) and KEYS
  (rebind 20 actions). Settings persist in
  `$VOXIDE_CONFIG` / `$XDG_CONFIG_HOME/voxide-pc/settings.conf`. CLI flags
  (`--res`, `--no-geometry-correction`, `--texture-filter`, `--widescreen`,
  `--fps`, `--scale`, `--fullscreen`, `--no-mouse-ui`, `--no-mouse-flick`)
  override saved settings.
- **Frame pacing / fixed-timestep loop**: the simulation always runs on the
  fixed 60 Hz tick clock. Default 60 Hz pacing is relative to the previous
  present (no absolute VBlank-grid snapping, so a 17 ms frame runs at ~53 fps
  instead of collapsing to 30 fps). `--fps N` (or the F2 menu) caps the render
  rate at 60/90/120/144/240 (or unlimited); when above 60 the game renders
  interpolated frames between sim ticks (camera interpolation, input/action
  side effects gated to sim ticks), so PC refresh rates never speed up or slow
  down game time. Demos always use the deterministic 60-step path. Widescreen
  renders a true 426x240 16:9 buffer with wider horizontal FOV and a centred
  320x240 UI; the F2 overlay also stays centred/unstretched when switching
  modes.
- **Mouse flick look**: live gameplay applies raw mouse deltas directly
  (`512` Q8 PS1-angle units per pixel at 100% sensitivity, scaled by
  `--mouse-sensitivity` and in-game look speed) so fast flicks are not capped
  by the right stick's maximum turn rate. `--speed`/demos: while recording or
  playing a PS1 demo the host automatically uses the original mouse->right-
  stick mapping, so recorded takes remain reproducible in VXDM format.

### Structured agent I/O

`--agent-listen 127.0.0.1:PORT` starts a single-client line-delimited JSON
server and drives the host on a deterministic virtual VBlank clock; once the
world loop starts, the game freezes at the frame boundary until the agent
steps it:

- On connect (and after each step) the server sends a `{"type":"state",...}`
  JSON line with frame, menu, player block/world coordinates, yaw/pitch,
  health/food/air, flags, selected slot, day/dimension, hotbar/inventory
  items (with names/counts/durability), and UI page/cursor/carry/craft/options
  state.
- `{"op":"step","frames":N,"buttons":B,"lx":128,"ly":128,"rx":128,"ry":128}`
  advances `N` frames with that PS1 active-high button mask/sticks and returns
  the resulting state. `buttons` uses the same bit mask as `--script`.
- `{"op":"state"}` requests the current snapshot immediately.
- `{"op":"mouse","x":127,"y":116,"click":"left"}` (or `buttons`, `wheel`)
  drives the PC UI cursor/clicks for inventory/menu control.
- `{"op":"quit"}` saves the card and exits.

`--script FILE` also accepts `mouse <frame> <x> <y> [buttons]` and
`wheel <frame> <delta>` directives (in 320x240 screen pixels), which drives
the same headless UI cursor for deterministic tests/captures.

### Low-address layout requirement

PS1 GPU ordering tables store 24-bit low-RAM packet addresses (`ptr as u32 &
0x00ff_ffff`). The host build therefore uses
`-C relocation-model=static -C link-arg=-no-pie` (in `pc/.cargo/config.toml`),
placing all game/SDK statics at fixed low addresses below 16 MiB so those
24-bit links resolve back to real host pointers. Do not enable PIE or move
the static data segment above 16 MiB without also changing the GPU/DMA
addressing layer.

### Presentation and audio

- The game still builds PS1 ordering tables and sends them through the same
  `psx_gpu`/`psx_rt::present` calls as on console; the host DMA walker pushes
  the exact packet words into the PS1 GPU rasterizer. Visual output is the
  console GPU software path rather than a separate PC renderer.
- SPU ADPCM samples are decoded from the host SPU RAM when a voice is keyed on
  and played through SDL2_mixer with the PS1 voice pitch/volume. XA music
  channels are decoded from `assets/music/MUSIC<n>.XA` / `assets/intro/INTRO.XA`
  into cached temporary WAVs and streamed through SDL2_mixer. Headless runs
  stay silent.
- `--speed N` scales the wall-clock VBlank cadence for fast headless/AI runs;
  normal play defaults to 1x (60 Hz).

## Platform mapping

| PS1 hardware / SDK | Host implementation |
| --- | --- |
| GPU GP0/GP1/VRAM | `voxide-ps1-gpu` PS1 GPU rasterizer + optional enhanced scaled/perspective rasterizer; 320x240 or 2x..4x RGBA to SDL texture/PPM |
| GPU DMA linked lists | `psx-io` linked-list walker over low-address OT/packet chains |
| SPU registers/RAM/ADPCM | `psx-io::host_spu` register file + RAM + ADPCM decode; SDL2_mixer |
| CD-ROM / ISO / XA | virtual disc of repo assets + synthesized WORLD.PAK; timeline XA player + decoded WAV music |
| SIO0 pad / memory card | `psx-io` byte-level DualShock + 128 KiB card model over `voxide-host` card file |
| VBlank / root counters / Presenter | `voxide-host` Instant clock + `psx-rt` synchronous Presenter |
| `psx_mc` hardware card | real `psx_mc::HardwareCard` over host SIO0 card model |
| `psx_pack` pack scanning | real `psx_pack::cd::find_entry`/loaders over host `SectorReader` |
| `psx_settings` profile | real profile code over host card/token |
| Keyboard/mouse/gamepad/tape | `voxide-host` input mapping into `psx_pad::PadState`; direct mouse-look channel + mouse UI + scripted pad/mouse tape |
| Agent interaction | `voxide-agent` snapshot + `voxide-host` TCP JSON-lines server (`--agent-listen ADDR`), deterministic `step` frame control |

## Parity matrix

| Area | PS1 | PC | Source of truth / test | Notes |
| --- | --- | --- | --- | --- |
| Game code | `game/src` | same `game/src` compiled natively | `pc/host/voxide-game` | not copied/ported; host-only cfg hooks |
| Saves/card/settings | VOXS v26 + v25/v24 | VOXS v26 + v25/v24 | `game/src/save.rs`, real `psx_mc`/`psx_settings` | card protocol round-trip + CLI/true-port tests |
| Terrain/worldgen/edits | shared | shared | `game/src/world.rs`, `edits.rs` | identical code path |
| Player/inventory/tools/UI | shared | shared | `game/src/main.rs`, `inv.rs`, `layout.rs` | identical code path + `LAYOUT<n>.DAT` |
| Mobs/AI/combat/vehicles | shared | shared | `game/src/mob.rs`, `vehicle.rs` | identical code path |
| Rendering | PS1 GPU commands | PS1 GPU commands rasterized on host | `voxide-ps1-gpu` | GPU state/texture/OT path, not a separate renderer |
| Audio/music/jukebox | SPU + CD-XA | decoded ADPCM voices + decoded XA WAVs | `psx-io::host_spu`, `voxide-host::xa` | no audio-CD drive |
| Boot intro | Purring Cat | Purring Cat (same PS1 code/assets) | `game/src/intro.rs`, `assets/intro` | `--skip-intro` host option |
| Demos/attract | VXDM v2 + CD/card demos | same code + virtual disc/card | `game/src/demo.rs`, `demo_run.rs` | `--demo N` direct start for tests |
| Input | DualShock 1 | keyboard/mouse/gamepad/scripted tape | `voxide-host` -> `psx-io` SIO0 | game sees `psx_pad::PadState` |
| Map editor/CLI | n/a | PC extras | `pc/src/bin/map_editor.rs`, `pc/src/main.rs` | separate host tool; shares save format |

## Testing and status

- `make host-tests` / `make layout-check` exercise the PS1 shared logic.
- `make compile` builds the PS1 image and passes cache/inline/stack gates.
- `make pc-test` runs the workspace tests: 111 old PC tooling/shared-module
  unit tests + CLI card/save/map-editor tests, host SDL/XA unit tests and
  the true-port headless smoke tests (`pc/tests/true_port.rs`: new-world render
  through the PS1 GPU path, load-slot from a PS1 card image, enhanced
  resolution/geometry correction, true widescreen framebuffer and agent I/O).
- Headless smoke examples:
  `voxide-pc --headless --skip-intro --new-world --seed 42 --card /tmp/c.mcd --shot /tmp/world.ppm --frames 30 --speed 4`,
  `voxide-pc --headless --skip-intro --card card.mcd --load-slot 7 --shot out.ppm --frames 20 --speed 4`.

Intentional remaining PC differences: no PS1 system-area license screen, no
optical audio-CD track playback, host window scaling/input mapping, and the
map editor remains a separate host tool for building saves.
