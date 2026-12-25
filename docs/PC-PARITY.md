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
  GPU's 320x240 VRAM output; integer window scaling/fullscreen and 4:3
  pillarboxing are host window features.
- PS1 pad input is mapped to PC keyboard/mouse and SDL gamepads; the game
  itself only sees `psx_pad::PadState` as on a console. A scripted pad tape
  (`--script`) provides deterministic input for AI experiments and tests.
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
- The only game-source changes for the host are three small
  `#[cfg(not(target_arch = "mips"))]` hooks in `game/src/main.rs`:
  `pub fn main` with `no_mangle` kept only on MIPS, host-only startup actions
  (`--new-world`, `--load-slot`, `--demo`), and `--skip-intro`. They compile
  out completely on the PS1 build.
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
  keyboard/mouse/gamepad mapping, relative-mouse look, scripted pad tape,
  headless PPM screenshots, virtual disc registry, memory-card image
  persistence, and SDL2_mixer playback of decoded SPU SFX and XA music.
- **`voxide-native`** — CLI parsing and entry point used by both
  `voxide-native` and `voxide-pc`.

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
| GPU GP0/GP1/VRAM | `voxide-ps1-gpu` PS1 GPU rasterizer; 320x240 VRAM to SDL texture/PPM |
| GPU DMA linked lists | `psx-io` linked-list walker over low-address OT/packet chains |
| SPU registers/RAM/ADPCM | `psx-io::host_spu` register file + RAM + ADPCM decode; SDL2_mixer |
| CD-ROM / ISO / XA | virtual disc of repo assets + synthesized WORLD.PAK; timeline XA player + decoded WAV music |
| SIO0 pad / memory card | `psx-io` byte-level DualShock + 128 KiB card model over `voxide-host` card file |
| VBlank / root counters / Presenter | `voxide-host` Instant clock + `psx-rt` synchronous Presenter |
| `psx_mc` hardware card | real `psx_mc::HardwareCard` over host SIO0 card model |
| `psx_pack` pack scanning | real `psx_pack::cd::find_entry`/loaders over host `SectorReader` |
| `psx_settings` profile | real profile code over host card/token |
| Keyboard/mouse/gamepad/tape | `voxide-host` input mapping into `psx_pad::PadState` |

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
  through the PS1 GPU path and load-slot from a PS1 card image).
- Headless smoke examples:
  `voxide-pc --headless --skip-intro --new-world --seed 42 --card /tmp/c.mcd --shot /tmp/world.ppm --frames 30 --speed 4`,
  `voxide-pc --headless --skip-intro --card card.mcd --load-slot 7 --shot out.ppm --frames 20 --speed 4`.

Intentional remaining PC differences: no PS1 system-area license screen, no
optical audio-CD track playback, host window scaling/input mapping, and the
map editor remains a separate host tool for building saves.
