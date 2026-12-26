# Slot inventory redesign

Status: shipped in 1.0.0 (started 2026-12-24 on `exp/slot-inventory`). This
changed the PS1 and PC inventory from count-per-item pools to real
Minecraft-style slots. It is the 0.10/1.0 foundation work described in
`docs/1.0-ROADMAP.md`; for the 1.1.0 v26 rolling window see
`docs/SAVE-CONVERSION.md` (v26 reads v25/v24).

## Progress

- Phase 1 done: `game/src/inventory.rs` + `tools/host-tests/tests/inventory.rs`
  provide the pure `ItemStack`/`SlotInventory` model, tool item ids, stack and
  durability metadata, merge/split/remove helpers, a generic fixed-slot helper
  for chests, 4-byte save-record form, old-counts/tools/armor/off-hand and
  chest migration, reverse legacy bridge, and fixed-width v25 player/chest slot
  codecs with tests.
- Phase 2/3/4 in progress: the runtime now uses `STOCK: SlotInventory` directly
  (real 36-slot storage/hotbar, per-stack tool/armor durability, real off-hand
  stack, 27-slot chest arrays, slot-based inventory/player/chest/furnace UI,
  HUD hotbar/durability/off-hand, curated 36-slot cheat kit), and VOXS v25
  reads/writes slot records directly while migrating v23/v24 saves. Pre-v23
  reader code (`MAGIC_V1`, `load_v1`, flat edits, old layout branches) has been
  removed. The old count-based UI was replaced; `inv.rs` is now the slot UI.
  Verified: compile + gate-disc + host tests, emulator gate smoke for new
  world -> place block -> save -> title -> load (edit + inventory restored),
  storage/player page navigation and off-hand placement. Free RAM rose to about
  53 KiB after removing count tables/old readers.
  1.1.3 playtest follow-up: a world holds 24 chests (were 16) and each chest slot
  holds a double stack up to 127 stackable items (`CHEST_STACK`); taking splits
  off a normal 64 stack. Furnace fuel is shown by item and smelts left and can
  be withdrawn with Cross/Square, with the fuel kind in the record's pad byte
  (old pad 0 reads as coal).
- Off-hand behavior: real stack, swap-hands, off-hand torch light, and L2
  fallback placement of an off-hand block/torch while the main hand holds a
  tool or is empty.
- PC side (pc-port): `pc/build.rs` shares `inventory.rs`, PC save format is
  v25 byte-compatible with the PS1 layout and reads/migrates v24/v23 through
  the shared slot model, and `tools/voxide-tools` save inspect/vacuum
  understands v25 chest records. The PC runtime now uses the real slot model
  directly (36-slot pack, armor/off-hand stacks, held tool items and
  per-stack durability, 27-slot chests, furnace input/output slot moves,
  slot-based inventory/chest/furnace screens, HUD hotbar/durability/off-hand,
  off-hand torch light and placement fallback, overflow drops). PC foliage
  break/decor parity matches PS1. The recipe book and creative catalogue are
  keyboard pages over the slot screens and read the shared frozen
  `LAYOUT0.DAT` revision (`layoutfile.rs` shared by `pc/build.rs`); demos/attract
  and gamepad input remain 0.11 parity work; the PC boot intro now matches
  PS1.
- Still to do: dedicated chest/furnace gate journeys, PC-port shared layout/UI
  parity sync, stale gate goldens/journeys refreshed for the new UI, and
  final 1.0 polish/release gates.
- Old creative demo/world snapshots: migration v23/v24 clears the legacy
  materialised-catalogue flag (`FLAG_CREATIVE_INV`) because 36 slots cannot hold
  the whole old count pool and `LAYOUT<n>.DAT` now freezes the catalogue. The
  old hotbar and as many storage stacks as fit are preserved; overflow kinds
  are dropped and creative access falls back to the virtual catalogue. Old
  demos that open the removed count-based inventory screen are documented as a
  pre-v25 playback limitation; the 0.13 attract-demo refresh re-records them on
  the slot UI.

## Why

Today's model is deliberately PS1-simple, but it does not feel like Minecraft:

- `INV` is `[u16; BLOCK_KINDS]`: a count per item kind. There are no real
  storage slots, only a sorted display of owned kinds plus 9 hotbar references.
- Tools are player stats (`Player::pick/axe/shovel/sword` + `tool_dur`), not
  items. Crafting a better tool replaces the tier and loses the old tool.
- Armor is stored partly as worn kinds and spare durability, with count-pool
  handling.
- Chests are 16 x `[u16; BLOCK_KINDS]` count tables, not 27-slot containers.
- The off-hand is only a reserve/swap slot; it has no gameplay effect.

The replacement should give players actual item stacks, let them keep old
tools, make the hotbar/off-hand meaningful, and provide one shared inventory
model for PS1 and PC.

## Locked decisions (from maintainer)

- Real **36-slot inventory**: 9 hotbar slots + 27 main storage slots.
- Tools and armor are **actual items with per-stack durability**.
- Mining speed and melee damage come from the **held item**; no automatic
  "best tool from the pack" replacement.
- **4 armor slots**.
- Keep the **off-hand slot** as a Deluxe extra and make it useful.
- **Furnace stays logically as it is** (input/fuel/output single slots or
  existing fuel/progress state); no need for a 27-slot furnace grid.
- **Chests become 27 real item-stack slots**.
- **Tabbed recipe-book crafting stays**; crafted outputs go into real
  inventory slots; 2x2 pocket crafting stays on the player page.
- **Creative inventory stays the sorted tabbed catalogue** (virtual in normal
  creative play), granting real stacks.
- Old demos: creative catalogue layout remains sorted; check committed demos
  for survival inventory use and preserve old playback with the frozen
  layout-revision/legacy path where needed.

## Data model

Use a fixed-size stack type shared by PS1 and PC (no heap):

```text
ItemStack {
    item: u8,        // AIR/empty when count == 0
    count: u8,       // 1..max_stack(item) (64 for normal stacks)
    durability: u16, // remaining uses for tools/armor/durable items;
                     // 0 for non-durable items; max from item metadata
}
```

Exact packing can change to minimize RAM/alignment; the semantics are what
matter. Item metadata should be one shared table, e.g.:

```text
ItemMeta {
    max_stack: u8,
    max_durability: u16,
    kind: ItemKind, // plain block/item, tool(class,tier), armor(tier,slot),
                    // food, placeable block, etc.
}
```

Notes:

- Existing item kinds 0..127 remain valid; tool recipe output sentinels
  (`CRAFT_PICK`, etc.) stop being inventory ids and become recipe-only
  instructions that produce real tool items.
- Define real item ids for tools (4 classes x 4 tiers) and any missing
  item/durability kinds, or reserve a tool item id space. Keep the shared item
  id space compatible with save serialization and `BlockTex`/icon mapping.
- `durability` is remaining uses, matching current `tool_dur`/`armor_dur`
  conventions; full `max_durability` is set at craft/migration. A stack of a
  non-durable item ignores it. Stackable items must match item; non-stackable
  tools/armor have max_stack 1.
- Durability loss is per held stack/tool; breaking removes the stack and shows
  the existing toast/sound. Armor durability lives on the armor slot stack.

### Player inventory state

```text
slots: [ItemStack; 36]   // 0..8 hotbar, 9..35 main storage
armor: [ItemStack; 4]    // helmet, chest, legs, boots
offhand: ItemStack
selected: u8             // 0..8 hotbar slot
```

- Remove the old `pick/axe/shovel/sword`, `tool_dur`, `armor_dur`, `weapon`,
  `offhand` item-kind reference, `SPARE` armor durability, and hotbar kind
  list once no compatibility path needs them.
- `HOTBAR_SEL` becomes `selected`; the held stack is `slots[selected]`.
- `Player::selected` currently stores a kind; update all UI/HUD/hand code to
  use the selected stack.
- Item pickup, crafting, drops, chest transfers, furnace input/fuel/output,
  recipe book, creative catalogue, tutorial, death-drop behavior, and save/load
  all operate on stacks through a small API (count, add, remove, move/swap,
  split, merge, durability wear, sort).
- Keep the existing prompt/input grammar (`hand.rs`), adapted to stacks:
  take/place/swap, half, one-by-one, quick-move, wear/off-hand actions.

## Gameplay rules

### Tools and held item

- Tools are items in any slot; selecting a hotbar slot holds that stack.
- Held pickaxe/axe/shovel determines block breaking speed and harvest ability;
  held sword/axe/pick/shovel/fist determines melee damage and attack speed.
  This replaces `tool_tier`/`equip::weapon_of` from player stats.
- Crafting a new tool adds a real item stack; if the inventory is full, refuse
  or drop according to the normal overflow rule (choose and test one).
- Old tools remain in storage/hotbar until broken, dropped, or moved to a
  chest. No auto-upgrade or auto-delete.
- Keep the existing durability/toast behavior tied to the item stack.
- `hud_tool`/hand rendering reads the held stack; no automatic target-based
  tool substitution. HUD hotbar shows real stacks and selected slot.

### Off-hand

The current off-hand is inert (display/swap/storage only). Give it real
Minecraft-like fallback behavior:

- Off-hand holds a real `ItemStack` (count/durability).
- Incoming items top up an existing matching non-empty off-hand stack before
  the hotbar/storage; an empty off-hand is not auto-filled.
- A torch in the off-hand provides the same held-torch light as a main-hand
  torch.
- L2/use first tries the main-hand stack (use/place/eat/interact as today).
  If the main hand has no usable action (for example a pickaxe/axe/shovel/sword
  on a block/air), fall back to the off-hand stack for block/torch placement
  or usable item actions.
- Off-hand placement consumes from the off-hand stack and uses the existing
  placement/refusal rules.
- L1+R1 swaps the selected main-hand stack with the off-hand stack.
- Death keeps inventory/off-hand as today; worn armor is taken off into the
  pack, and any armor piece that is no longer worn because the pack is full is
  dropped at the death spot instead of staying equipped.
- Decide and test whether shields/other off-hand items exist (likely not in
  Alpha/Deluxe; fallback primarily for torches/blocks and generic usable
  items).

### Armor

- Armor pieces are ordinary item stacks in `armor[0..4]` with durability on the
  stack.
- Wearing from inventory moves the stack into the matching armor slot; taking
  off moves it back to inventory (with full-slot refusal/drop rule).
- Armor points/toughness calculation reads `armor` stacks.
- Remove `SPARE`/count-pool special cases; migration turns old worn armor and
  spare uses into slot stacks.

### Stacking/limits and drops

- Normal stack limit 64 (existing item rules may override; tools/armor = 1).
- Dropped item entities need `ItemStack` data so a dropped tool keeps its
  durability; pickup merges into matching stacks and leaves excess on the
  ground if the inventory is full.
- Chests/furnaces and the player use the same stack helpers.
- Creative virtual catalogue still gives full stacks; normal survival uses
  real slots and max-stack rules.

## Containers

### Chests

- Replace `CHEST_INV: [[u16; BLOCK_KINDS]; MAX_CHESTS]` with 27 `ItemStack`s
  per chest (exact count/RAM measurement during implementation).
- Chest UI offers a 27-slot pane with the same slot actions (take/place/half/
  quick-move/one-by-one), plus your 36-slot inventory/hotbar pane.
- Save v25 stores non-empty chest stacks; old count tables convert
  deterministically to stacks (for example ascending item id order, split into
  64-count stacks) so old chest contents are preserved.
- Quick-move/full-stack behavior must match existing prompt rules and leave
  source intact if destination cannot accept all items.

### Furnaces

- Per maintainer: furnace logic stays as it is conceptually: input kind/count,
  fuel units, output kind/count, progress/XP.
- UI moves stacks between inventory slots and the furnace's input/fuel/output
  slots using the same stack rules (fuel accepts valid fuel stacks, output
  takes smelt result, etc.).
- Any simplification must still preserve existing smelting/fuel/XP behavior
  and save compatibility.

## Creative inventory

- Normal creative remains the sorted tabbed catalogue (virtual: all entries
  shown; taking an item materialises a stack in hand/source slot) without
  filling the 27 storage slots with 64 of every item.
- Catalogue tabs/order remain the frozen `LAYOUT<n>.DAT` tables.
- Materialised creative snapshots (`FLAG_CREATIVE_INV`) used by demos must map
  cleanly to slots in v25 migration; old demos retain their catalogue behavior.
- L3/sort remains available for the hotbar (and consider an optional storage
  sort); sorting must keep the selected item/slot sensible and not lose
  durability.

## UI layout

- The 9x4 current grid (4 rows of 9) already fits 3 main rows + hotbar row on
  PS1 320x240; use a real 27-slot grid + hotbar row with the same slot frame
  and cursor rules.
- Player/inventory page: armor slots, off-hand slot, 2x2 pocket craft, and
  tabbed recipe book remain; place them so 320x240 stays readable and existing
  prompt bar conventions fit.
- L1/R1 page between player page and catalogue/recipe tabs as today; container
  screens show player storage and chest/furnace side by side or paged as
  needed.
- Keep the same four-action grammar and prompt bar; update prompt wording and
  touch controls/README.
- Creative catalogue remains a sorted list of kinds (not free-form storage).

## Save format v25 and migration

Bump `VOXS` layout to v25. **v25 is locked in as the in-development format
until 1.0 / the next stable release is done**: if later 1.0 work needs more
format changes, fold them into v25 instead of naming v26 (saves made by
pre-1.0 development builds are not promised to be compatible with each other).
After the stable release freezes v25, future format changes bump to the next
version.

From v25 onward use a **rolling compatibility window of the previous two
formats**: the v25 build reads and converts v24 and v23 (plus v25 itself) into
the new model, and drops the old v1..v22 readers to save code/RAM. Older saves are converted by loading and re-saving them in an
older compatible build first (for example 0.9.1 reads v1..v24 and writes v24);
see the conversion guide (`docs/SAVE-CONVERSION.md`). Old builds do **not**
need to read new v25 saves (one-version-apart forward incompatibility is
expected and fine). Change `game/src/save.rs` and `pc/src/save.rs` together;
card filenames/titles/settings stay compatible. The 0.9.x demo files embed v24
snapshots, so they stay inside the rolling two-format window.

v25 payload:

- 36 player slots, 4 armor stacks, off-hand stack, selected hotbar index.
- Existing player stats (health/food/XP/position/etc.) stay as before; remove
  redundant old tool-tier/weapon state or leave ignored compatibility bytes.
- Chests store 27 stack records (item/count/durability), only non-empty entries
  packed/sparse as appropriate for card size.
- Furnaces keep their existing logical fields; confirm no unintended layout
  change.
- Keep exact card-space preflight and old-save fallback behavior.
- Planned placement: keep the pre-inventory header bytes and selected hotbar
  byte (`41`); use the existing 256-byte inventory area at `52..308` for the
  fixed 164-byte player section (36 slots + 4 armor + off-hand, 4 bytes each;
  52..216), leaving the rest zero/padded. Keep the later extras/world/weather/
  equip offsets unchanged so only the inventory and chest records change;
  write the old tool/armor/item durability fields as zero. Chest records for
  v25 become 27 fixed 4-byte stack records (108 B) instead of the old
  kind-count table. Exact constants and payload bounds are finalized when
  `save.rs` changes.

Migration v23/v24 -> in-memory v25 model (v1..v22 go through the older-build
conversion guide first):

1. Expand old count-per-kind inventory into 36 slots (stack sizes up to 64;
   keep selected/hotbar order first, then remaining kinds into main storage).
2. Convert each old tool tier + durability into one tool item stack of the
   crafted tier (if tier > 0) placed sensibly (hotbar/main) with remaining
   uses. Old lost tools cannot be recovered, but current tools/durability are
   preserved.
3. Convert old worn armor (+ spare durability) into armor stacks; convert old
   off-hand kind + count into an off-hand stack.
4. Convert old chest count tables into 27-slot stacks.
5. Preserve world edits/chests/furnaces/current save behavior; v25 writes new
   layout on next save. If an old item kind is invalid/out of range, use the
   existing defensive behavior and document it.

Also update `tools/voxide-tools` save-inspect/vacuum/tests, PC save tests,
and migration fixtures.

## Demo compatibility

The frozen layout-revision system freezes creative catalogue/recipe/furnace
tables, not the underlying inventory mechanics. Before changing playback:

- [x] Audit committed `assets/demos/DEMO1..8.VXD` and card demo fixtures for
      whether they open the inventory (Triangle) or use hotbar/inventory actions.
      DEMO1 has no inventory open; DEMO2 has none; DEMO3/4/5/6/7/8 open the old
      count-based inventory (DEMO1 is survival with no inventory screen, DEMO7
      is survival with one inventory open, the rest are creative).
- [x] Keep the sorted creative catalogue screen behavior so creative demos
      that only use the catalogue/hotbar continue to replay. Creative catalogue
      tabs still read the frozen `LAYOUT<n>.DAT` tables.
- [x] Old creative materialised snapshots (`FLAG_CREATIVE_INV` in v23/v24)
      migrate to the virtual creative catalogue on load while preserving the
      old hotbar and up-to-36-slot storage; overflow is dropped because the old
      count pool could hold every kind at once. Survival count pools migrate to
      36 slots deterministically (hotbar first, then ascending item id).
- [x] Legacy pre-v25 demo playback path: `game/src/legacy.rs` is activated
      only while loading a v23/v24 demo snapshot. It restores the old
      count-per-kind inventory, global tool tiers, armor/off-hand/weapon stats
      and the old tabbed inventory screen input/draw rules, so old attract/card
      demos (including Sun Pyramid) replay their recorded actions while normal
      play and new recordings use the real slot model.
- [x] Demo snapshots are VOXS payloads; old snapshots load via migration. The
      refreshed DEMO1..6/8 are v25/layout 1 recordings with matching slot
      hotbar/inventory inputs; DEMO7 stays legacy v24/layout 0 via `legacy.rs`.
      Creative hotbar/selected order is preserved; survival overflow beyond 36
      slots is dropped.
- [x] PS1 attract/demo gate journey added (`tests/demo-attract.toml`: title
      ATTRACT MODE loads a CD demo, cancels to title, card unchanged); PC parity
      scenarios stay on the deferred `pc-port` branch.

## PS1 budget and implementation constraints

- No heap/allocator; fixed static tables and `no_std`; no floats/64-bit except
  reviewed sites. Run `make compile` no64/cache/inline/linker gates.
- Estimate: 36 slots x ~4 B + 4 armor x 4 B + off-hand 4 B is small (about
  168 B), and chests 16 x 27 x ~4 B (~1.7 KB) should be **less** than current
  16 x 128 x 2 B (~4 KB) count tables. Verify actual struct padding and update
  `LIMITS.md` / `pgo/voxide.layout` as needed.
- Keep hot paths (inventory/chest/crafting/save) out of size-optimized code
  where performance matters; watch code size and PGO ordering changes.
- Follow `docs/QUIT-TO-TITLE.md`: update the reset inventory/chest/hotbar/
  off-hand/cursor state list.
- Update `docs/DEMO-SYSTEM.md`, `README.md`, `pc/README.md`, `LIMITS.md`, and
  `CHANGELOG.md` as behavior changes.

## Implementation phases

1. **Shared model + tests**: item metadata, `ItemStack`, slot inventory API,
   stack/durability/merge/sort helpers; host tests in `tools/host-tests` and PC
   tests.
2. **Save v25 + migration**: PS1 and PC serializers/readers together; fixtures
   for v23/v24 migration and v25 round-trip; drop pre-v23 reader code to
   reclaim RAM; create `docs/SAVE-CONVERSION.md` and update save-inspect/vacuum.
3. **Core gameplay**: held tool mining/combat, armor slots, durability on
   stacks, drops/pickup, crafting outputs into slots, off-hand fallback/light.
4. **UI**: 36-slot grid/hotbar, armor/off-hand/2x2 craft page, chest 27-slot
   screen, furnace transfers, prompt bar and tutorial updates.
5. **Creative + demos + reset docs**: virtual sorted catalogue, materialized
   snapshots, demo audit/legacy path, `QUIT-TO-TITLE.md`.
6. **PC parity**: share the model/UI/tables, PC tests and cross-platform save
   fixtures; update `docs/PC-PARITY.md` matrix.
7. **Polish and release**: update roadmap checkboxes, run all gates/hardware
   tests, then merge as part of the next milestone (not a silent 0.9.x patch).

## Decisions still to make during implementation

- Exact item id assignment/storage and whether tool classes share ids with tier
  or use distinct item ids.
- Exact overflow rule when crafting/picking up into a full inventory (drop at
  player vs refuse with toast; test both).
- Whether off-hand accepts all usable items or only torches/blocks/food; keep
  behavior explicit in UI prompts.
- Optional storage sort key; keep creative sorted as required.
- Whether old survival demos need a real legacy playback branch after the demo
  audit.
