VoXide Deluxe (PSX)  -  v0.7.3
===============================

A Minecraft-style survival sandbox for the PlayStation 1, written in Rust on
top of the PSoXide SDK.

This public release is built from the repository without the Sony PlayStation
license/splash screen and without the Purring Cat Studios intro soundtrack;
the intro logo plays silently.

New in v0.7.3:
- Tamed wolves can sit: L2 on PS1 / right-click on PC with a non-food item
  toggles sit/follow (meat still heals). Sitting wolves stay put, do not
  follow, teleport, chase or bite, and render as a low loaf. Wild wolves are
  tamed by using a bone on them; tame/sit show a brief message. The sit flag
  uses the old unused wolf-record pad byte, so saves stay VOXS v23 and older
  clients still read them (standing).
- Saplings grown into trees now log every trunk and leaf cell as edits, so
  reloading keeps the full tree instead of just the base stump.
- Decorating leaves that decay now roll the same 1-in-20 sapling drop as
  leaves broken by hand.
- Refreshed PGO layout leaves 8,248 B free in the shipping PS1 link.

Includes the v0.7.2 additions:
- AIR edit coalescing on save/load: leaf decay and breaking placed leaves in
  random order left dozens of fragmented AIR boxes; saving or loading now
  re-boxes AIR overrides into maximal cuboids (never increasing the record
  count). One standard tree settles to its optimal 8 AIR edits instead of
  around 17 fragmented ones.
- The WORLDS menu shows READING THE MEMORY CARD IN SLOT 1... before scanning
  the card (and when refreshing after a delete), instead of looking frozen.
- Fresh settings default to TUTORIAL OFF and UI SAFE AREA 90% for TV overscan;
  existing saved settings keep their values. The PC port's fresh UI safe area
  default is also 90%.
- Refreshed PGO layout leaves 9,144 B free in the shipping PS1 link.

Includes the v0.7.1 additions:
- Diagonal lines of one block (horizontal and 3D stair-step runs) are now one
  edit record, just like a box, within the fixed 4,096-record limit.
- Saves use VOXS v23: diagonal lines share the 6-byte world record with a 0xF
  marker; older saves v1-v22 still load and old diagonal single-cell saves
  compress into line records. PS1 and PC stay byte-compatible.
- Double doors: two same-wall door leaves keep their closed panels coplanar and
  get mirrored hinges so either leaf opens outward independently. New door
  hinge states live after every old palette id, so old saves decode unchanged.
- Loading large saves no longer freezes: v22+ packed records load through a
  direct canonical append instead of quadratic overlap/merge scans, and load/
  reset no longer applies the edit log and remeshes the whole ring twice.
- Leaves at loaded-chunk edges no longer decay just because the trunk sits in
  an unloaded neighbour; that passive leak had been filling the edit reserve
  with AIR edits while walking around. Genuine trunkless leaves still decay.
- Fixed a false WORLD EDIT LIMIT when overwriting a cell inside an existing box
  or line.
- Refreshed PGO profile/layout leaves 14,376 B free in the shipping PS1 link.

Includes the v0.7.0 additions:
- R3 picks the block under the crosshair onto the hotbar (survival requires
  owning it; creative stocks it). Hold Select to drop a whole stack, and hold
  Triangle in a chest or furnace to quick-move every stack in that pane; L3
  sorts the hotbar by name.
- The death screen shows where you died, respawn repeats the coordinates, and
  CHEATS adds TO DEATH POINT. Loading, respawning or arriving in a portal lifts
  you out of solid blocks if needed.
- The worlds list shows the highlighted save's mode, world type, difficulty,
  day, edits, dimension, blocks and free card space, and opens on the last world
  loaded or saved. Loading over unsaved changes asks for a second Cross press.
- SHOW COORDINATES moved from CHEATS to Video Settings. STICK SETTINGS adds
  LOOK SPEED Y; GAMEPLAY adds TOGGLE SPRINT and TOGGLE SNEAK.
- Survival polish: durability warnings, clearer furnace status (smelting item,
  fuel in smelts, progress percent), slowly decaying leaves when no trunk is
  nearby, and two-block-tall fence collision so entities cannot jump fences.
- VOXS v22 remains the save format; older saves v1-v21 still load. The refreshed
  PGO profile/layout leaves 34,088 B free in the shipping PS1 link.

Includes the v0.6.2 additions:
- Grass spreads to open dirt next to grass, including diagonally across slopes
  and steps, at a 5/20 chance once per minute. It does not need sunlight and
  respects the edit store like any other world change.
- Removed the legacy 5x5x6 spawn/arrival pocket carve that deleted blocks around
  spawn points and load or portal arrival positions. Terrain around arrivals
  is preserved.

Includes the v0.6.1 additions:
- Edit boxes now use world coordinates instead of being cut at every chunk
  border. A wall, floor, roof, line or filled cuboid of one block is one record
  even when it spans chunks (up to 128 blocks per horizontal axis). The 4,096
  record limit is unchanged, but older saves compress immediately on load.
- Saving uses VOXS v22 with a compact world-box record; older saves still load
  and adjacent chunk-local boxes merge into one world box on load.
- Chunk reset and terrain-match cleanup clip a cross-chunk box around the
  target chunk, keeping edits elsewhere intact.
- PS1 RAM is trimmed by lowering the AO quad pool to 384 so the larger world
  box table and save buffer fit with 17,960 B free; faces past the budget draw
  flat. `MAX_FACES` stays 3000.

Includes the v0.6.0 additions:
- Edits are stored as axis-aligned boxes: walls, floors, roofs, fence lines,
  pillars and filled cuboids of one block compress into one record. The same
  4,096-record budget can now hold tens of thousands of placed blocks.
- Saving uses VOXS v21 with packed box records; older saves still load.
  Overwriting a block inside a box splits it cleanly, and chunks regenerate
  with matching edit cells still pruned.
- The loading screen now appears before a saved world is read from the memory
  card and before dimension changes rebuild the chunk ring.

Includes the v0.5.2 additions:
- PS1 free RAM raised by trimming the shared face arena and AO packet pool;
  gameplay limits and save compatibility unchanged.

Includes the v0.5.1 additions:
- RESET CHUNK... can protect chunks with Triangle (`[P]`); protected chunks
  are skipped when marking or resetting, and saves now use format v20.
- Saves check the exact free memory-card space first: a full card leaves the
  old save intact and SAVE SETTINGS reports MEMORY CARD FULL.
- A failed or stalled soundtrack stream shows REINSERT GAME DISC in the HUD,
  title and jukebox and retries until the game disc is back.
- The jukebox lists the soundtrack only when the game disc is inserted, shows
  only audio-CD tracks for an audio CD, and shows INSERT DISC for an empty tray.
- Fixed GitHub release packaging so the downloads publish.

Includes the v0.5.0 additions:
- Eleven-piece soundtrack: the four Mulula VGM Loops pieces plus seven CC0
  OpenGameArt tracks (Crystal Cave and Mysterious Ambience play twice).
  The title screen starts music immediately; in a world every piece waits the
  same 10 to 20 minutes, including the first. The credits card lists every
  track and artist.
- Random title splashes that ripple letter by letter, with 23 new lines.
- Saved edits that match regenerated terrain are pruned when a chunk reloads.
- Flowing water and lava no longer overwrite solid blocks sideways.
- MOVE and LOOK DEADZONE settings can be raised to 60 for older controllers.
- Synced with upstream VoXide 0.4.5's December PSoXide SDK and project checks.

To run:
  - Boot voxide.cue in a PS1 emulator (PSoXide, DuckStation, PCSX-Redux), or
  - burn voxide.cue/voxide.bin to a CD-R and run on a modchipped console.
  - Keep voxide.bin and voxide.cue together.

Music: Mulula VGM Loops, Simple Piano Music Vol 1, CC BY 4.0,
https://mululavgmloops.itch.io/, plus CC0 OpenGameArt tracks by Brandon75689,
Augmentality, Brandon Morris, Écrivain, cynicmusic / The Cynic Project, and
Tsorthan Grove. Full credits and licenses: assets/pack/CREDITS.md in the repo.

Game code is GPL-2.0-or-later. VoXide is an original implementation inspired by
Minecraft; it ships no Mojang assets and is not affiliated with Mojang or
Microsoft.
