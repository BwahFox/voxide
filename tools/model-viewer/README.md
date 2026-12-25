# Voxide Deluxe Model Viewer

A small pygame viewer for the game's cuboid mob, Void Dragon and held-block
models. The box recipes, mob dimensions, face palettes and 16x16 face/hide
tiles mirror `game/src/main.rs` and `game/src/tex.rs` — including the PS1
species-specific silhouettes (chicken, creeper/sapper, spider, flyers, and
cow horns, sheep wool, wolf muzzle/ears/tail details) — so proportions or texture reads
can be checked quickly without booting the PS1 build. Ordinary mobs share a
common world scale (so chickens read smaller than pigs/cows); huge models like
the Void Dragon and Wailer still scale to fit the frame.

```bash
python3 tools/model-viewer/viewer.py          # interactive
make model-viewer                              # same thing
```

Controls: arrows/A-D rotate, W/S or Up/Down pitch, mouse drag/wheel orbit and
zoom, N/P or Tab/Shift+Tab cycle models, F cycles mob facing, Space toggles
the walk cycle, K toggles the sitting wolf loaf pose, G toggles the ground
grid, R resets, Esc quits.

For headless snapshots (the window is not needed):

```bash
SDL_VIDEODRIVER=dummy python3 tools/model-viewer/viewer.py \
    --snapshot models.png --all
SDL_VIDEODRIVER=dummy python3 tools/model-viewer/viewer.py \
    --snapshot pig.png --model pig --yaw -25 --pitch -12
SDL_VIDEODRIVER=dummy python3 tools/model-viewer/viewer.py \
    --snapshot wolf-sit.png --model wolf --sit
```

Requires Python 3 and `pygame` (`python3 -m pip install pygame`).
