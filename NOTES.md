# My VoXide changes (notes as of 2026-12-19)

## Where everything is

| Work | Branch | Folder | Pushed to my fork? |
| --- | --- | --- | --- |
| Height limit fix (issue #3, PR #4) | `fix-height-limit-items` | `~/.build/voxide` | yes |
| Tutorial setting fix (issue #5, PR #6) | `fix-tutorial-setting` | `~/.build/voxide-tutorial` | yes |
| Both fixes together | `combined-fixes` | `~/.build/voxide-combined` | yes |
| Regions + packed saves (includes both fixes) | `regions-poc` | `~/.build/voxide-regions` | **no** |

Both PRs were open when last checked. Each regenerates `pgo/voxide.layout`, so
whichever is merged second will conflict there: regenerate it, don't hand-merge.

## Build

```bash
cd ~/.build/voxide-regions
T=~/.cache/voxide-toolchain
export RUSTUP_HOME=$T/rustup CARGO_HOME=$T/cargo PATH=$T/cargo/bin:$PATH
make disc GAME_NAME=VoXide-regions        # -> dist/voxide.cue + .bin
make host-tests
```

`GAME_NAME` keeps the copy in `~/Downloads/ps1 games/` from overwriting others.

After changing game code, `make disc` may fail because the layout is stale.
Regenerate it first:

```bash
make pgo-order FRONTEND=$T/PSoXide-emulator/target/release/frontend
```

## What `regions-poc` does

- NEW WORLD opens a screen showing the memory card: Endless, or 1 to 4 regions.
- A region is 128x128. 1 has walls; 2 and 3 loop east-west; 4 is a 2x2 that
  loops both ways. Select at a border crosses.
- With 2+ regions, each region has 4096 edits, and the Inferno and Void have
  2000 each, in their own files. Portals save and load like borders.
- Endless and 1 region share 4096 edits across all dimensions.
- Chests (16) and furnaces (8) are limits for the whole world.
- Saves are packed (format 16). Released saves load; these don't load in the
  released game.

| World | Peak card blocks, with settings (of 15) |
| --- | --- |
| Endless / 1 region | 7 |
| 2 regions | 10 |
| 3 regions | 12 |
| 4 regions | 14 |

Code: `game/src/regions.rs` (borders, swapping), `newworld.rs` (creation
screen), `save.rs` (files), `edits.rs` (packing, edit limits).

## Tested / not tested

Tested in the PSoXide emulator with 32-block regions (`HALF` in `regions.rs`
set to 16, then restored to 64): all four regions visited, an Inferno round trip,
a dug block surviving crossings and a cold load, a crowded card refused.

Not tested: **anything on real hardware**, chests across regions, dying in the
Inferno or Void, the Void, 3 regions looping, card missing/full/swapped during a
crossing, speed.

## PS1 test list (spare card)

1. [ ] 2 regions: place blocks, save, power off, load.
2. [ ] Fill a chest, cross over and back.
3. [ ] Inferno and back; check builds on both sides.
4. [ ] 4 regions: walk one way until back at the start.
5. [ ] Watch for frame drops and long crossings.
6. [ ] Cross with no card inserted. Never pull it during a write.

## Known rough edges

- Crossing moves the respawn point (replaces a bed), clears mobs and dropped
  items, and probably restarts crop growth.
- Terrain doesn't match across the looping edges.
- A saved 2+ region world refuses to save to a card lacking its other regions.
- If a card can't hold the old and new world together, the old one is deleted
  before the new one is written.
- A portal home returns to the region you left from.
- Memory is tight: about 18 KB spare below the startup safety line. `build.rs`
  relaxes limits for the throwaway measuring link only.

## Ideas not built

- Raising the per-region edit limit (RAM and card space both constrain it).
- Chest limit above 16 (likely costs more card blocks).
- 5 regions (dropped to make room for Inferno and Void).
