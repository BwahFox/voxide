# Alpha 1.1.2_01 baseline audit

Status snapshot for the 1.0/1.1 audit: what VoXide Deluxe carries from the
Alpha-era target, what is a Deluxe extra, and what was intentionally decided
otherwise. PS1 is the primary target; PC parity is tracked in
`docs/PC-PARITY.md` and is finished after the PS1 feature freeze.

Status values: **present**, **polished**, **missing**, **intentionally
different**, **Deluxe extra**.

| Area | Alpha-era? | PS1 status | 1.0 decision |
| --- | --- | --- | --- |
| Normal / flat / sky-island overworld | Normal + flat; sky is Deluxe | present/polished | Keep all three |
| Inferno / Void dimensions, portals, dragon | Deluxe extra | present/polished | Keep |
| Building blocks, ores, wood/stone/glass/snow/clay/wool/colored wool | present, colored wool Deluxe | present | Keep |
| Crops, wheat, saplings/trees, flowers, tall grass | present; lighter generated foliage Deluxe | present/polished | Keep; foliage auto-pops and meadow density is reduced |
| Fluids (water/lava source + flow) | present | present | Keep |
| Redstone dust, torches, levers, doors, pistons, TNT | present | present/polished | Keep |
| Stairs, slabs, fences, ladders, beds, signs, chests, furnaces, enchanting table, jukebox | present; jukebox/CD extra | present/polished | Keep |
| Boats | present | present/polished | Included (PS1 first); save tail, water steering, break item |
| Rails + minecarts | present | present/polished | Included (PS1 first); 1.1 adds auto-shaped sloped rails (flat NS/EW + four slopes) and gravity/downhill momentum in the save tail |
| Falling sand/gravel | present | missing | Skipped unless it fits the PS1 RAM/CPU budget cheaply; not required for 1.0 |
| Item stacks, tools, armor, durability, food, off-hand | Alpha + Deluxe off-hand/durability model | present/polished | Slot model (v25), held tools, manual food with L2 |
| Crafting | Alpha 2x2 + table; Deluxe tabbed recipe book | present/polished | Keep 2x2 pocket grid + recipe book, frozen `LAYOUT<n>.DAT` revisions |
| Furnace smelting/fuel | present | present | Keep; slot input/fuel/output UI |
| Passive mobs (pig, cow, sheep, chicken) | present | present/polished | Species box models + textured faces/animations on PS1: chicken legs/wings/beak/wattle; pig/cow/sheep snouts, pig nose, cow horns, sheep wool |
| Hostile mobs (zombie, skeleton, creeper/sapper, spider) | present | present/polished | Keep; creeper swell/charged flash; sapper four short legs, spider two body segments + eight legs |
| Deluxe mobs/dimensions (wraith, ember, wailer, charred skeleton, dragon) | Deluxe extra | present/polished | Keep; flyer wings/bob, wolf ears/tail and sitting loaf |
| Health, damage, armor, death/respawn | present | present | Death keeps inventory/off-hand; armor unequips with overflow drops |
| Hunger, saturation, exhaustion, regen/starvation | present (simplified Alpha-like) | present | Food only eaten on purpose with L2/use; no automatic eating |
| Farming, breeding, taming, trading, fishing | present; fishing is Deluxe/simple | present | Fishing yields `RAW_FISH` item; manual eating |
| Sleeping through nights | present | present | Keep bed/respawn + sleep rules |
| Enchanting, potions, XP | Deluxe extras | present | Keep; enchant table XP levels, potion timers |
| Creative tabbed catalogue | Deluxe extra | present | Shared frozen layout revision; current revision 1 |
| Off-hand slot | Deluxe extra | present | Real stack, torch light, placement fallback, L1+R1 swap |
| Plant sway | not required | skipped | Plants stay static; no sway work |
| Colored lighting | not required | deferred | Post-1.0 consideration; no engine work for 1.0 |
| Save/card limits, 99 world slots, hidden demo slots | Deluxe design | present | VOXS v26 rolling window (reads v25/v24); card preflight exact |
| Demo record/playback, attract mode, frozen layout revisions | Deluxe extra | present/polished | Keep; old pre-v25 demos use `legacy.rs`; DEMO1..6/8 refreshed to v25/layout 1, DEMO7 still legacy |
| Boot intro (Purring Cat Studios) | Deluxe extra | present | Keep; public build uses non-copyrighted assets |

## Known deliberate deviations

- **Tabbed recipe-book crafting** keeps the console-style recipe list and 2x2
  pocket grid rather than a free-form crafting table GUI.
- **Hunger and food** use a simple hunger/saturation clock; eating is manual
  only (hold L2 / use with a food item in hand), never automatic.
- **Save/card limits** are fixed by the PS1 memory card (99 worlds, hidden
  demo slots, 4,096-edit store, fixed vehicle/sign pools) rather than
  unbounded PC-style storage.
- **Boats/minecarts** are deliberately compact: boats steer on open water with
  drag and wake particles; minecarts follow connected flat and sloped rail
  cells with port matching, automatic cornering and simple slope gravity
  (1.1.0). Furnace/powered minecarts and storage carts remain out of scope.
- **Colored lighting** and **falling sand/gravel** are post-1.0/optional
  unless a cheap safe PS1 implementation falls out of normal polish.
