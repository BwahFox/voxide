# Edit boxes

VoXide keeps the player's edits as disjoint axis-aligned boxes and straight
diagonal line runs of one block each. A single cell is a 1-cell box; a wall,
floor, roof, line, pillar, fence run or filled cuboid of one block grows into
one box. A straight stair-step diagonal (horizontal or 3D, one cell per step)
is one line record. The edit limit is fixed at `CAP = 4096` records. The
external API still iterates the cells a shape covers, so replay, lighting,
containers, crops and saves see ordinary cell edits.

## World-coordinate boxes (0.6.1 / VOXS v22)

Since 0.6.1 a box is stored in **world coordinates**, not per chunk. A record is
8 bytes (two `u32` words):

- `x0`/`z0`: 15-bit offset from -16384 (world range -16384..=16383 blocks).
- `x1-x0`, `z1-z0`: 7 bits each (extent up to 127, i.e. up to 128 cells / 8
  chunks per horizontal axis).
- `y0`, `y1`: 6 bits each; block: 8 bits.
- Dimension is implicit from three sorted record runs (`dim_n`), so no bits are
  spent on it.

Records inside a dimension are sorted by home chunk (the chunk holding the
box's minimum corner) and then by minimum cell. Lookups binary-search only the
home chunks a box of extent at most 127 can reach (a 9x9 chunk window around
the target). There is no per-chunk record index; a dense cluster of boxes in a
small area makes edits, blasts and chunk sync cost scale with the local box
count rather than with all 4,096 records.

Why it matters: an 80-cell line crossing 5 chunks is **one record**; a 32x32
floor crossing four chunks is one record; a single box can cover up to
128x128x64 cells. Loading a 0.6.0 VOXS v21 save (chunk-local boxes) merges
adjacent same-block boxes across chunk borders when their union is a box, often
freeing hundreds of edit slots immediately. A full 0.6.0 city save with 4,096
chunk-local boxes loaded as 2,299 world boxes and 1,797 free slots.

Limits:

- Boxes longer than 128 cells in x or z split into multiple records.
- World x/z are limited to ±16,384 blocks; an older save with chunks outside
  that range is rejected by the v22 reader.
- Home chunks and protected chunks are capped at 256 (`CHUNKS`), as before.
- `clear_chunk` and `sync_chunk` clip a cross-chunk box to the target chunk and
  leave the rest of the box intact. `clear_chunk` is atomic: if clipping would
  need more than 4,096 records or 256 chunk headers, it clears nothing.
- Overwriting a cell inside a box splits the box around that cell (up to six
  pieces); an edit that would need more room is refused with the usual
  `WORLD EDIT LIMIT` toast.

## Diagonal lines (0.7.1 / VOXS v23)

A straight diagonal line of one block is one record, like a box: it has a
start cell, one of ten canonical steps `(dx,dy,dz)` with at least two non-zero
components (each -1, 0 or 1), a length of 2..128 cells, and the block. The
canonical start is the smaller x endpoint (or smaller z when x is fixed), so
lookups can search home chunks in the right range. Overwriting a cell splits a
line into up to two line pieces plus the new cell; chunk sync/reset clip it to
line pieces; merging joins collinear adjacent lines and lone diagonal
neighbours. Line and box records share the 4,096-record table and an 8-byte
RAM record; the line flag is a separate 4 KiB byte array.

The packed edit section keeps the chunk-grouped layout:

- chunk header: dim u8, chunk x/z i16, record count u16 (protected in top bit)
- single cell: 3 B
- x-run: 4 B
- chunk-local box: 5 B
- world box: 6 B (tag top bits `11`, block u8, 3 bytes of x/z extent and y1)
- diagonal line: 6 B, same world-record tag and size, with the top nibble of
  the 24-bit payload set to `0xF`, then direction (4 bits), length-2 (7 bits),
  and zeroed spare bits. Box payloads always have a zero top nibble.

v15-v22 packed saves and older cell/run saves still load; loading old
single-cell diagonal saves merges them into line records. The v23 reader
rejects coordinate ranges or directions a line cannot encode. Old 0.7.0
readers refuse v23 saves at the version field. `CARD_MAX` does not grow
because a line record is the same 6 bytes as a world box.

## Diagonal ribbons (0.8.0 / VOXS v24)

A ribbon is one straight diagonal line (one of the 8 two-axis directions: the
four 3-D directions have no perpendicular axis) swept across 2..=16 cells along
the line's zero-step axis, one-sided in the positive axis direction. It covers
staircase walls, ramps, sloped roads and bridge decks in one record instead of
one per step row. Thickness 1 is canonicalised to a plain line. The RAM record
keeps the same 8-byte layout (spare line bits 15..18 hold thickness-1; the
per-record kind byte is 0 box / 1 line / 2..16 ribbon thickness, same 4 KiB
array). The card uses a 6-byte world record with marker nibble `0x1`,
thickness-1 in payload bits 7..10 (bits 11..15 zero), direction 4 bits and
length-2 7 bits.

Overwriting a cell splits a ribbon into at most four pieces (two line-index
ribbons plus up to two thickness pieces); chunk clipping yields one ribbon and
chunk subtraction at most four; `sync_chunk` drops matching cells and clips
the rest. Live edits merge parallel diagonal line layers and column-built
thickness runs into ribbons, and the save/load compaction pass recognises
existing box strips as ribbons. v1-v23 saves still load; old v23 readers reject
v24 at the version field. `CARD_MAX` does not grow.

## RAM and rendering trade-off

The 8-byte world-box table costs about 10 KB more RAM than the 5-byte
chunk-local table, and the 6-byte card record grows `BUF`/`JOB` by about 8.6 KB
in the worst case. To fit the PS1 image, `MAX_AO_QUADS` was trimmed from 640 to
384, recovering 28,672 B (2 arenas x 256 quads x 56 B). The 0.7.1 line flag
adds 4 KiB; with the refreshed PGO profile/layout the 0.7.1 shipping link
leaves 14,376 B free (0.7.2 adds the 512 B bit-packed 16x16x16 AIR-coalescing scratch grid and
the save/load reboxing pass, leaving 9,144 B free; 0.7.3 wolf sit/stand adds
a small mob field and render/AI branches, leaving 8,248 B free; 0.8.0's v24
ribbons plus Sky Islands/cheats and the size pass leave 9,656 B free; 0.8.1's
loading-backdrop and reset-screen fixes leave 9,560 B free). Faces past
the 384-quad AO budget draw flat, so dense lit scenes lose more per-vertex AO than with 640; `MAX_FACES`
stays 3000.

`Edits::record_box` is a fast box-insert helper used by tools and generators;
gameplay still edits cell by cell.
