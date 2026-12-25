# Converting older saves

Status: draft guide for the 1.1.0 / VOXS v26 release (2026-12-25).

From VOXS **v25** onward, new builds keep a rolling compatibility window of the
current save format plus the **previous two formats**:

- **v26** (1.1.0) reads and converts **v25** and **v24** saves on load. It
  keeps the v25 slot-inventory layout and adds the sloped-rail palette states
  (ids 233..238; all older cell ids stay put).
- v25 (1.0.0) read and converted v24 and v23.
- Saves older than **v24** are not read by v26; convert them in an older
  compatible build first. For example **0.9.1** reads VOXS v1..v24 and writes
  v24, which v26 reads directly; or **1.0.0** reads v23/v24/v25 and writes
  v25. Pre-v23 saves also pass through **0.9.1** -> v24 -> v26.

Old builds do not need to read new saves; v24 and earlier reject v25/v26 at
the version field, and v25 rejects v26. This is expected (the same way an
older Minecraft release cannot read a newer save).

## Before converting

1. **Back up the memory-card image.** On PS1, use a memory-card manager or
   copy the card image on PC. On PC, copy the `.mcd`/`.mcr` file.
2. Keep the card with free space available for the re-save.

## PS1 memory card

1. Boot the older compatible build (for example 0.9.1).
2. Load the world from the card, then use `SAVE WORLD` or
   `SAVE AND QUIT TO TITLE` to write it back in a format the newer build reads:
   0.9.1 writes v24, or 1.0.0 writes v25.
3. Boot the 1.1.0 (v26) build, load the world, and save again to write v26.
4. Verify the world and keep the backup until you are satisfied.

## PC card image

The same steps work entirely on the PC port with the corresponding older and
newer builds and `--card PATH` pointing at the card image. The card files keep
the same names and titles, so no export/import is required for a normal
conversion. You can also use the CLI `voxide-pc card extract` / `import` tools
if you want to move a payload without booting the game.

## Demos

0.9.x demo files embed VOXS v24 snapshots and 1.0.x demos embed VOXS v25
snapshots; both remain inside the v26 rolling window, so those demos load
directly in 1.1.0. Demos recorded with much older pre-demo builds do not exist;
a future format drop beyond the two-version window will need its own conversion
note here.

## Automatic conversion helper (planned, after v26/1.1 freezes)

A host-side helper should make card conversion one step for players instead of
requiring a manual old-build re-save:

- planned command/tool (for example a `voxide-pc save convert` CLI plus a thin
  wrapper script) reads a `.mcd`/`.mcr` memory-card image;
- scans the card's world and demo files, reports every detected VOXS version,
  and rejects/handles unknown data;
- always writes a timestamped backup of the original card image first;
- converts all valid worlds (and snapshots where supported) to a chosen target
  format supported by the release the player wants (for example v26 for 1.1,
  v25 for 1.0 or v24 for 0.9.1), using conversion code kept in the host
  tool/PC port rather than in PS1 RAM;
- prints a clear per-file summary and does not modify the input on failure.

The PS1 build stays lean with only the rolling two-format reader; the host
converter can carry the longer historical conversion path. Build/finalize this
after the 1.1 format is frozen at a stable release so the target format is
final.
