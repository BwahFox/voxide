VoXide Deluxe (PSX)  -  v0.5.0
===============================

A Minecraft-style survival sandbox for the PlayStation 1, written in Rust on
top of the PSoXide SDK.

This public release is built from the repository without the Sony PlayStation
license/splash screen and without the Purring Cat Studios intro soundtrack;
the intro logo plays silently.

New in v0.5.0:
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
