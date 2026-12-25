# PC 1:1 parity plan

Status: tracking document (updated 2026-12-25 for 1.1.1). PC lives on
`pc-port`; 1.1 gameplay/saves/demos/rendering/UI are in sync and remaining
parity polish is tracked below.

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

- **Rendering**: PC draws species-specific multi-box mob silhouettes with
  shared PS1 face tiles and body-hide textures, gait, distance LOD, shadows,
  hurt/priming/charged flashes, textured bobbing/spinning drops, first-person
  arm and held block/item/tool/bow models, PS1 horizon haze, square sun/moon,
  night stars, drifting cloud deck, sunset warmth and top-surface lighting.
  Arrows and particles are functional but still simpler than PS1's detailed
  models/effects; final visual comparison polish remains.
- **UI**: PC title/worlds/create-world/pause/controls/demos/inventory/chest/
  furnace screens follow the PS1 1.1 layout, wording and frozen `LAYOUT1.DAT`
  tables, and OPTIONS uses the PS1 paged tree (VIDEO/SOUND/STICKS/GAMEPLAY)
  with PC display rows under VIDEO. Mouse/keyboard prompt wording is
  PC-native; PS1 sign on-screen-keyboard modal replay remains simplified.
- **Content tables**: PC reads the shared `layoutfile.rs` format, compiled-in
  `LAYOUT1.DAT` and per-demo `LAYOUT<n>.DAT` assets on demo playback.
- **PS1 features absent on PC**: only the PS1 system-area license screen and
  optical CD audio drive path (documented exceptions). VXDM demo recording /
  playback / DEMOS list, CD demo discovery, title-song-end attract, ATTRACT
  MODE chaining, demo guards, boats/minecarts/sloped rails, world copy/delete,
  keyboard shortcuts and the Purring Cat intro match PS1.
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

- [x] VOXS v26 slot-inventory + sloped-rail save/load byte-compatible on PS1
      and PC, including the vehicle tail after signs.
- [x] PC uses the same rolling window as PS1: reads v24/v25/v26 and migrates
      v24 identically through the shared slot inventory model; v23 and older
      saves go through `docs/SAVE-CONVERSION.md`.
- [x] Card files, titles and grass-block card icons match; settings use the
      shared `psx-settings` profile. Split-world preflight rules are tracked
      below.
- [x] Save tests: v24 migration, v26 round-trip with vehicles and rail states;
      PS1 v26 slope fixtures and v25 rail-world cards load on PC, and a
      PC-written v26 card validates in the PS1 host tools. Cross-play fixtures
      remain worth extending for every new format field.

### 2. Inventory and UI parity

- [x] PC uses the same 36-slot + armor/off-hand model, tool/durability rules,
      held-item action rules, chest slots and furnace/off-hand behavior.
- [x] PC reads the same frozen `LAYOUT1.DAT` recipe/catalogue tables as PS1
      (boats, minecarts, rails).
- [x] PC loads a demo's `LAYOUT<n>.DAT` revision from assets during demo
      playback (`pc/src/layout.rs`, tested with layout 0/1 demos).
- [x] Title, worlds/create-world, pause, controls, OPTIONS (paged tree), demo
      list/recording prompt, inventory, chest and furnace screens follow the
      PS1 geometry, prompts and menu flow; sign-OSK modal replay remains
      simplified polish.
- [x] PC mouse/keyboard shortcuts are conveniences on top of the shared screen
      flow (same screens/actions, PC key labels).
- [x] Creative catalogue remains the same sorted tabbed catalogue on both.

### 3. Entity and world presentation parity

- [x] Both platforms draw the same species-specific mob models with textured
      faces/bodies and distance LOD; shapes, proportions, gait,
      hurt/priming/charged flashes and shadows match.
- [x] Dropped items render as textured bobbing/spinning sprites on PC.
- [x] Held item/arm models, sky horizon haze, square sun/moon, stars, cloud
      deck, sunset warmth, top-surface lighting and weather darkening match
      PS1 at 320x240; arrows/particles are present and functional (final detail
      polish remains).
- [x] PS1 performance remains within 30 fps and RAM gates; PC renderer keeps
      the same 320x240 logical frame.

### 4. PS1 features on PC

- [x] Boot intro: Purring Cat Studios timeline/audio and skip behavior.
- [x] Boats, minecarts and flat/sloped rails with the same fixed-point physics,
      placement auto-shaping, drops and VOXS v26 vehicle tail as PS1.
- [x] World copy (first free slot) and delete on the world list, with card
      validation and grass-block icons.
- [x] VXDM v2 demo playback and recording on PC using the shared semantic
      input codec (including hotbar L1/R1 frames, jukebox audio commands and
      menu-screen input frames); PC input maps into the same actions.
- [x] Card DEMOS list, CD `DEMO*.VXD` discovery/loading from repo assets,
      title-song-end attract, ATTRACT MODE continuous chain, demo guards and
      missing-asset failure handling.
- [x] `LAYOUT<n>.DAT` frozen revisions loaded by PC for demos exactly as PS1.
- [x] Gamepad support with PS1-compatible button semantics, deadzones and
      resting-centre calibration (SDL controller polled in `pc/src/sdl.rs`).
- [ ] Any PS1 feature that is intentionally not portable is listed in the
      documented exceptions section.

### 5. Cross-platform parity tests

- [x] PC replays the committed PS1-recorded CD demos (all DEMO1..8 complete
      cleanly; DEMO1 and legacy DEMO7 layout-0 covered by tests) and PC-written
      VXDM files validate and round-trip through recording/playback.
- [x] PC tests cover demo card write/list/delete, pause-menu record flow,
      DEMOS list, attract exclusion, layout revision loading/restoration and
      demo record/playback state equality.
- [ ] Deterministic scenario fixtures still compare world/player/mob/
      inventory state checkpoints against PS1 gate runs beyond saves/demos.
- [x] CI/checklist runs host tests, PC tests, gate journeys and clean-checkout
      release build; example saves archive is packaged by release workflow.

## Parity matrix template

Keep this table updated as work lands. Status values: `shared`, `match`,
`diff`, `missing`, `n/a (intentional)`.

| Area | PS1 | PC | Source of truth / test | Notes |
| --- | --- | --- | --- | --- |
| Saves/card/settings | v26 + v25/v24 | v26 + v25/v24 | shared payload tests | byte-compatible v26 layout incl. vehicle tail; both runtimes use slots |
| Terrain/worldgen/edits | working | working | shared modules + tests | verify parity scenarios |
| Blocks/items/recipes/layouts | working | match | `LAYOUT1.DAT`, shared tables | boats/minecarts/rails in revision 1; per-demo revision loading live |
| Player/inventory/tools | 36-slot model | 36-slot model | `SLOT-INVENTORY.md` + PC tests | runtime/UI live; shared `LAYOUT1.DAT` tables live |
| Mobs/AI/combat | shared rules | shared rules | shared `mob.rs` | rules shared; rendering textured + LOD |
| Vehicle/rails | flat + sloped (v26 tail) | flat + sloped (v26 tail) | shared rail states + PC vehicle tests | boats, minecarts, auto-shaping, gravity, cornering |
| Fluid/fire/TNT/redstone/weather | working | working | shared/shims | add state compare |
| UI screens | PS1 layout | PS1-style screens + PC options/prompts | shared layout/tables | options page grouping still PC-flat |
| Mobs/entity rendering | textured cuboids + LOD | textured cuboids + LOD; faces/bodies/drops/held items/sky | shared mob rules + hide/face tiles | arrows/particles simpler; visual polish |
| Audio/music/jukebox | disc/XA + CD | decoded XA + mixer | shared plan/data | no audio-CD swap |
| Boot intro | Purring Cat | Purring Cat | shared intro assets | match |
| Demos/attract | VXDM + CD/card | VXDM + CD/card + attract | shared `demo.rs` + layout revisions | record/playback/attract/layouts live; tested |
| Input | DualShock | keyboard/mouse + SDL gamepad | shared actions | gamepad semantics + resting calibration + demo semantic mapping live |
| Map editor/CLI | n/a | extra | PC tools | keep compatible |

## Definition of done for PC

- [x] No PC screen/entity/system is an obviously temporary placeholder when
      compared with PS1.
- [x] Every feature listed in `pc/README.md` is either matched on PC or in the
      documented intentional-exceptions list.
- [x] `pc/README.md` no longer calls the port experimental; remaining gaps are listed explicitly.
- [x] Demo/save cross-platform fixtures pass consistently (PS1 demos replay on
      PC; PC demos/cards validate byte-compatibly; broader state compare pending).
