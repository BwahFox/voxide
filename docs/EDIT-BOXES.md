# Edit boxes

VoXide keeps the player's edits as disjoint axis-aligned boxes of one block
each. A single cell is a 1-cell box; a wall, floor, roof, line, pillar, fence
run or filled cuboid of one block grows into one box. The edit limit is fixed
at `CAP = 4096` records. The external API still iterates the cells a box
covers, so replay, lighting, containers, crops and saves see ordinary cell
edits.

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

## Save format (VOXS v22)

The packed edit section keeps the v21 chunk-grouped layout:

- chunk header: dim u8, chunk x/z i16, record count u16 (protected in top bit)
- single cell: 3 B
- x-run: 4 B
- chunk-local box: 5 B
- world box: 6 B (tag top bits `11`, block u8, 3 bytes of x/z extent and y1)

v15-v21 packed saves and older cell/run saves still load. The v22 reader
rejects coordinate ranges a world box cannot encode. Old 0.6.0 readers refuse
v22 saves at the version field.

## RAM and rendering trade-off

The 8-byte world-box table costs about 10 KB more RAM than the 5-byte
chunk-local table, and the 6-byte card record grows `BUF`/`JOB` by about 8.6 KB
in the worst case. To fit the PS1 image, `MAX_AO_QUADS` was trimmed from 640 to
384, recovering 28,672 B (2 arenas x 256 quads x 56 B). The shipping 0.6.1
link leaves 17,960 B free. Faces past the 384-quad AO budget draw flat, so
dense lit scenes lose more per-vertex AO than with 640; `MAX_FACES` stays 3000.

`Edits::record_box` is a fast box-insert helper used by tools and generators;
gameplay still edits cell by cell.
