# Design note: edit boxes across chunk borders

Status: hypothetical follow-up to the edit-box store. Not implemented.

## What exists now

The edit store in `game/src/edits.rs` replaces per-cell edits with
disjoint axis-aligned boxes of one block each. A single block is a 1-cell box;
a wall, floor, pillar, fence line or filled cuboid grows into one box when the
cells have the same block byte and form a cuboid.

Current constraints:

- Fixed static storage: `CAP = 4096` records, no allocator, `no_std` PS1 target.
- Each record is 5 bytes: `lo: u16`, `hi: u16`, `blk: u8`.
- `lo`/`hi` are chunk-local cell indices, each packing
  `x (4 bits) | z (4 bits) | y (6 bits)`, stored as `(y << 8) | (z << 4) | x`.
  The fields are the minimum and maximum cell of an inclusive box.
- Records are grouped by chunk. Each of up to 256 chunk headers stores
  dimension, chunk `(cx, cz)`, record start/count and the `PROTECTED` flag.
- `for_chunk`/`for_each` expand boxes back to cells for replay, lighting,
  containers, crops and save/load.
- Save format VOXS v21 stores the packed chunk-grouped boxes (single 3 B,
  x-run 4 B, 3D box 5 B); v20 cell/run saves still load.
- A box crossing a chunk border has to become one chunk-local box in each
  chunk it touches. A 32x16 wall crossing one border costs 2 records; a long
  wall costs one record per chunk it intersects, not per block.

The remaining inefficiency is therefore **the number of chunks a shape spans**,
not its volume.

## Why exact global boxes are awkward

Making one record span arbitrary chunks is not mainly a geometry problem. It
changes every operation that assumes a chunk owns a contiguous run of records:

1. **Coordinates no longer fit the record.** A chunk-local cell is 14 bits.
   An arbitrary world box needs either world `(x, z)` coordinates (two `i32`s
   or `i16` chunk coordinates plus offsets) or a fixed larger tile. A 10-12 B
   record at 4096 slots would add 20-28 KB over the current 5 B records, more
   than the shipping image has free (about 17 KB, with `MAX_AO_QUADS=640`).
2. **Chunk replay needs a way to find intersecting boxes.** `for_chunk` is
   currently a contiguous slice walk. A box crossing chunks must either be
   referenced from every chunk it intersects, duplicated, or every chunk replay
   must scan the whole record table.
3. **Chunk reset and protection become shape edits.** `clear_chunk` currently
   deletes whole records. Resetting one chunk must clip a cross-chunk box,
   remove only the part inside that chunk, and leave the rest intact. A box
   touching both a protected and an unprotected chunk needs the same split
   logic when a chunk is reset.
4. **`sync_chunk` must clip too.** Dropping edits that match freshly generated
   terrain is per chunk; a box spanning two chunks may match in one and differ
   in the other, requiring a clipped split rather than a whole-box drop.
5. **Save format and PC parity.** v21 records are chunk-grouped. Cross-chunk
   records need a new layout or a canonical ownership/clipping rule, plus a
   matching PC reader/writer and old-version readers.
6. **Ordering and disjointness.** Split/merge operations must preserve
   non-overlapping boxes and last-write-wins semantics across chunk borders.

These are bookkeeping and representation problems more than maths, but they
touch the whole store.

## Candidate designs

### Option A: fixed 2x2-chunk supertiles (smallest change)

Group records by aligned **2x2-chunk tiles** (32x32x64 blocks) instead of by
single chunks.

- A tile-local cell now needs `x/z` 5 bits each and `y` 6 bits = 16 bits per
  corner. `lo`/`hi` stay `u16`, so the record stays **5 bytes** and fits the
  existing RAM layout.
- A wall crossing a chunk border *inside the same 2x2 tile* becomes one record.
  A house or wall spanning up to 32 blocks in x/z is usually one record.
- Boxes still split at **supertile** borders, so a 64-block wall across two
  tile columns costs 2 records instead of 4 (or 4 instead of 16 cells, etc.).
- Chunk replay filters/clips boxes in the tile to the requested chunk:
  `for_chunk(cx, cz)` walks the tile's records and emits only cells inside the
  requested chunk.
- Chunk reset/protection still needs clipping: clearing a chunk removes only
  the portion of any tile box inside that chunk, splitting the box if it
  extends into a neighbour. `sync_chunk` does the same for base matches.
- Trade-off: max tile count with fixed headers is 256 tiles = up to 1024
  chunks of spatial coverage, and metadata/protection remains per chunk or
  needs a per-tile protected mask. It reduces border splits by 2 in each axis
  without growing records or the save payload.

A 4x4-chunk tile needs 6 bits each for x/z per corner: `lo`/`hi` become 18 bits
each, either 3 bytes per corner (6 B record) or a different packing, costing
more RAM and card bytes.

### Option B: true world-coordinate boxes (exact one-shape semantics)

Store each box once with world coordinates, e.g.:

- origin chunk `(cx, cz)` as `i16` pair, local min/max x/z as 4-6 bits and y as
  6 bits (or world block `i16`/`i32` coordinates), block byte;
- a per-chunk index or an on-demand scan to find boxes intersecting a chunk.

Pros: one shape is always one record, regardless of chunk count.

Costs:

- Record size grows to ~8-12 B, so `CAP = 4096` no longer fits unless the cap
  becomes byte-budgeted or other buffers shrink. A fixed **byte arena** for
  edit records (variable-length records, compacted like the RLE block store)
  is a possible alternative to fixed arrays: "4096 storage slots" becomes
  "N bytes of edit storage", which matches the user's "4096 slots is roughly
  how much free RAM we give edits" model.
- Per-chunk replay needs an index: for each record, a linked list/bitmap of
  intersecting chunks, or a small spatial hash. Index entries themselves cost
  RAM when a box spans many chunks. Alternatively scan at most 4096 boxes per
  chunk load; on a 33 MHz R3000 that may be too costly when loading the ring.
- Reset/protection/sync all need 3D clipping and box splitting around
  arbitrary chunk boundaries, plus careful merge/re-fragmentation rules.
- Save format v22, PC parity, validation and worst-case fixtures.

This is the "right" exact model, but it is a larger project and would likely
consume the RAM headroom won by the box store.

### Option C: save-time cross-chunk coalescing only

Keep chunk-local boxes in RAM for simplicity; when writing a v22 card payload,
merge adjacent boxes across chunk boundaries into world-coordinate records for
the card. On load, split them back into chunk-local records (or load
world-coordinate boxes and clip). This reduces card bytes, not the in-game
4096-record limit, and adds a second representation. Low gameplay risk, but
doesn't fix the runtime edit budget.

## Recommendation

If this is pursued, start with **Option A (2x2 supertiles)**:

1. Change box coordinates from chunk-local 4/6/4 bits to tile-local 5/6/5 bits;
   record size and `CAP` unchanged.
2. Make tile headers (dim, tile cx/cz, start/count, protection) replace or wrap
   chunk headers; keep a per-chunk protected mask if protection must stay
   per chunk.
3. Update `for_chunk`, `count_chunk`, `sync_chunk`, `clear_chunk` and editing
   queries to clip a tile box to the requested chunk. Reuse the existing
   `split_around` idea but split on a chunk plane as well as around a cell.
4. Preserve disjointness and `has_room_for` preflight when a reset/sync or
   overwrite requires splitting; keep the "leave intact if no room" fallback.
5. Bump the save format (v22) with tile-grouped records; keep v15-v21 loading.
   Update `pc/src/save.rs` and shared `edits.rs` together.
6. Test with a cell-level oracle: every operation (record, overwrite, chunk
   reset, protection, sync, save/load, unload/replay) must match a flat
   per-cell reference; add cross-border walls spanning 2x2 and 4x1 tiles and
   worst-case card payloads.

Only move to Option B/byte-budget world boxes if exact arbitrary cross-chunk
boxes are worth a larger rewrite and a different edit-budget model.

## Non-goals

- No mesh/rendering change: edits are still expanded to cells during chunk
  replay and lighting.
- No change to VOXS v20/v21 compatibility: those formats stay readable; new
  writes use the new version.
- No requirement that every shape in a chunk be one box: overlapping, mixed
  blocks, stateful blocks and irregular shapes still decompose into multiple
  disjoint boxes.
