VoXide Deluxe (PSX)  -  v0.5.2
===============================

A Minecraft-style survival sandbox for the PlayStation 1, written in Rust on
top of the PSoXide SDK.

This public release is built from the repository without the Sony PlayStation
license/splash screen and without the Purring Cat Studios intro soundtrack;
the intro logo plays silently.

New in v0.5.2:
- PS1 free RAM raised from 10,856 B to 30,200 B by trimming the shared face
  arena and AO packet pool. Gameplay limits, save format and behaviour are
  unchanged; AO faces past the budget still draw flat, and the per-chunk face
  ceiling stays at 3000 so truncation cannot start closer to the camera.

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
