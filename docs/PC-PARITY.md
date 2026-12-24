# PC 1:1 parity plan

Status: planning document (2026-12-24). PC is currently described as
experimental on `pc-port`; 1.0 requires it to present the same VoXide Deluxe
game as the PS1 build.

## Definition of parity

PC matches the **PS1 VoXide Deluxe build**, including Deluxe extras, in
content, rules, presentation, UI, saves, demos and settings. It does not have
to match Java Alpha 1.1.2_01 independently, and it does not have to copy PS1
bugs or PS1-only hardware limitations.

Allowed differences:

- No Sony PlayStation license/splash screen in public PC builds.
- No optical drive / audio-CD swapping; the built-in soundtrack and jukebox
  work the same otherwise.
- Windowed/software-rendered presentation may scale the 320x240 logical frame
  (auto-fit integer window scale, fullscreen, aspect-preserving 4:3
  pillarboxing), but the logical layout and art match.
- PC-native keyboard/mouse and optional gamepad are supported in addition to
  the PS1 control semantics; menu flow and prompts remain recognizably the
  same game.
- PC map editor and CLI tools remain extras.

## Known gaps today

These are the concrete reasons PC still feels like a half-baked
reimplementation rather than a port:

- **Rendering**: PC now draws species-specific multi-box mob silhouettes
  (bipeds, quadrupeds, chickens, spiders, flyers, dragon) with gait, shadows
  and hurt/priming/charged flashes, but its models are still flat-coloured
  rather than PS1's face/body-textured models and distance LOD. Dropped items
  and particles are also simpler on PC.
- **UI**: PC now uses the PS1-style slot inventory/chest/furnace screens and
  held-item grammar; its recipe book and creative catalogue are still PC-local
  tables rather than loaded `LAYOUT<n>.DAT` revisions, and the full UI pass
  remains.
- **Content tables**: PC now reads the shared `layoutfile.rs` format and the
  compiled-in `LAYOUT0.DAT` revision for recipes/creative tabs; per-demo
  `LAYOUT<n>.DAT` loading arrives with VXDM demo playback.
- **PS1 features absent on PC**: VXDM demo recording / playback / DEMO list,
  continuous attract mode, title attract behavior, some demo/layout
  compatibility rules, optical CD audio. (The Purring Cat boot intro now
  matches PS1.)
- **Input**: keyboard/mouse plus an SDL gamepad path with PS1-style semantics,
  deadzone settings and resting-centre calibration; remaining work is parity
  polish/remapping rather than a missing path.
- **Testing**: shared modules are tested, but there is no systematic
  cross-platform replay/state comparison for world/player/mob/inventory state.
- **Inventory model**: shared `inventory.rs` and the real slot runtime/UI are
  now live on both PS1 and PC; shared layout/recipe tables remain.

## Architecture: one game definition, two targets

The goal is not to merge the renderers or duplicate thousands of lines of
logic by hand. It is to make the **data and rules** live once and have small
target layers.

### Shared pure modules (`game/src` copied by `pc/build.rs`)

Already shared: block states/palette, edits, shapes, textures, units, music
plan/data, blast/fire/redstone/mob/sleep/bow rules, and saves' payload
semantics.

Extend with shared, renderer-agnostic definitions:

- **Item/inventory model** from `docs/SLOT-INVENTORY.md`: item metadata,
  stack rules, slot layout, tool/armor/durability rules, crafting recipe
  tables from layout revisions.
- **Mob model descriptors**: part boxes, face/body tile/material references,
  pivot/facing/limb animation parameters, hitbox relationship. PS1's GTE
  renderer and PC's software renderer both consume the same descriptors.
- **Held/dropped item/block model descriptors** and particle/effect kinds.
- **UI screen specifications**: geometry/layout, slot pages, labels, focus
  order and action meanings where practical. Renderer-specific draw calls can
  differ, but screen behavior, positions and prompts should come from one
  definition.
- **Settings/action mapping** and semantic input actions (`hand.rs`-style
  grammar) so keyboard/mouse/gamepad translate into the same actions.

Where full code sharing is impractical (GTE/PS1 OT vs PC software rasterizer),
share the definitions and add visual/state parity tests rather than copying
layout constants by hand.

### PS1-only hardware layers

PC keeps host implementations for disk/card/SDL/audio, and has no need for the
PS1 `.boot` overlay, SCPH BIOS license area, or disc motor/XA hardware path.
Those must not leak into shared gameplay code.

## Planned parity work

### 1. Save and format parity

- [x] VOXS v25 slot-inventory save/load byte-compatible on PS1 and PC.
- [x] PC uses the same rolling window as PS1: reads v23/v24/v25 and migrates
      v23/v24 identically through the shared slot inventory model; pre-v23
      saves go through `docs/SAVE-CONVERSION.md` (0.9.1 first).
- [ ] Card files, settings, titles and preflight rules match byte-for-byte.
- [ ] Save tests: round-trip and old-version fixtures shared across PS1 host
      tests and PC tests; a PS1 save loads on PC and vice versa. (PC has a
      v24-to-v25 migration fixture and v25 round-trip coverage; the PC runtime
      now speaks slots directly.)

### 2. Inventory and UI parity

- [x] PC uses the same 36-slot + armor/off-hand model, tool/durability rules,
      held-item action rules, chest slots and furnace/off-hand behavior.
- [x] PC reads the same frozen `LAYOUT0.DAT` recipe/catalogue tables as PS1.
- [ ] PC loads a demo's `LAYOUT<n>.DAT` revision from disc/assets during demo
      playback.
- [ ] Shared screen geometry and prompt language for inventory, crafting,
      chest, furnace, signs, title, pause/options, world list, loading.
- [ ] PC mouse/keyboard shortcuts are conveniences on top of the shared screen
      flow, not a separate UI.
- [ ] Creative catalogue remains the same sorted tabbed catalogue on both.

### 3. Entity and world presentation parity

- [ ] Both platforms draw the same species-specific mob models, textures,
      face directions, animations, hurt/priming/charged flashes and shadows.
- [ ] Held items, dropped items, arrows, TNT, particles, sky/sun/moon/clouds,
      lighting/fog and weather effects share descriptors and match visually at
      320x240.
- [ ] PS1 performance remains within 30 fps and RAM gates; PC renderer can be
      simpler internally but must match the logical frame.

### 4. PS1 features on PC

- [x] Boot intro: Purring Cat Studios timeline/audio and skip behavior.
- [ ] VXDM v2 demo playback and recording on PC using the same semantic input
      codec; PC keyboard/mouse/gamepad input maps into the same actions.
- [ ] Card DEMOS list, CD `DEMO*.VXD` discovery/loading from the repo assets,
      title-song-end attract, ATTRACT MODE continuous chain, demo guards and
      disc-removal equivalent (asset/missing-file failure).
- [ ] `LAYOUT<n>.DAT` frozen revisions loaded by PC for demos exactly as PS1.
- [x] Gamepad support with PS1-compatible button semantics, deadzones and
      resting-centre calibration (SDL controller polled in `pc/src/sdl.rs`).
- [ ] Any PS1 feature that is intentionally not portable is listed in the
      documented exceptions section.

### 5. Cross-platform parity tests

- [ ] A deterministic scenario fixture feeds the same seed, world flags,
      initial save/state and input tape to PS1 (gate/headless) and PC CLI.
- [ ] At checkpoints compare: world edits/blocks, player position/health/
      hunger/XP, inventory slots/durability/selected slot/off-hand, mobs,
      drops, TNT/redstone/fluid state, day/weather, save bytes where relevant.
- [ ] Cross-play fixtures: PS1-recorded demo plays on PC; PC-recorded demo
      plays on PS1 or is explicitly converted; card saves round-trip.
- [ ] CI/checklist runs host tests, PC tests, gate journeys and clean-checkout
      release build.

## Parity matrix template

Keep this table updated as work lands. Status values: `shared`, `match`,
`diff`, `missing`, `n/a (intentional)`.

| Area | PS1 | PC | Source of truth / test | Notes |
| --- | --- | --- | --- | --- |
| Saves/card/settings | v25 + v24/v23 | v25 + v24/v23 | shared payload tests | byte-compatible v25 layout; both runtimes use slots |
| Terrain/worldgen/edits | working | working | shared modules + tests | verify parity scenarios |
| Blocks/items/recipes/layouts | working | partial | `LAYOUT<n>.DAT`, shared tables | remove PC copy |
| Player/inventory/tools | 36-slot model | 36-slot model | `SLOT-INVENTORY.md` + PC tests | runtime/UI live; shared layout tables pending |
| Mobs/AI/combat | shared rules | shared rules | shared `mob.rs` | rendering differs |
| Fluid/fire/TNT/redstone/weather | working | working | shared/shims | add state compare |
| UI screens | PS1 layout | compact PC UI | shared specs | full pass needed |
| Mobs/entity rendering | textured cuboids + LOD | species box silhouettes + gait/shadows | shared mob rules; model pass pending | textured faces/bodies still needed on PC |
| Audio/music/jukebox | disc/XA + CD | decoded XA + mixer | shared plan/data | no audio-CD swap |
| Boot intro | Purring Cat | missing | shared intro assets | add |
| Demos/attract | VXDM + CD/card | missing | demo format + layout revisions | add + cross-play |
| Input | DualShock | keyboard/mouse + SDL gamepad | shared actions | gamepad semantics + resting calibration live |
| Map editor/CLI | n/a | extra | PC tools | keep compatible |

## Definition of done for PC

- [ ] No PC screen/entity/system is an obviously temporary placeholder when
      compared with PS1.
- [ ] Every feature listed in `pc/README.md` is either matched on PC or in the
      documented intentional-exceptions list.
- [ ] `pc/README.md` no longer calls the port experimental when 1.0 ships.
- [ ] Cross-platform replay and save fixtures pass consistently.
