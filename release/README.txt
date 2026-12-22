VoXide Deluxe (PSX)  -  v0.6.2
===============================

A Minecraft-style survival sandbox for the PlayStation 1, written in Rust on
top of the PSoXide SDK.

This public release is built from the repository without the Sony PlayStation
license/splash screen and without the Purring Cat Studios intro soundtrack;
the intro logo plays silently.

New in v0.6.2:
- Grass now spreads to open dirt next to grass, including diagonally across
  slopes and steps, at a 5/20 chance once per minute. It does not need sunlight
  and respects the edit store like any other world change.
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
