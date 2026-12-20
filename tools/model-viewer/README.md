# Voxide Deluxe PC Model Viewer

A small pygame viewer for the game's cuboid mob, Void Dragon and held-block
models. The box recipes, mob dimensions, face palettes and 16x16 face/hide
tiles mirror `game/src/main.rs` and `game/src/tex.rs`, so rough proportions or
texture reads can be checked quickly without booting the PS1 build.

```bash
python3 tools/model-viewer/viewer.py          # interactive
make model-viewer                              # same thing
```

Controls: arrows/A-D rotate, W/S or Up/Down pitch, mouse drag/wheel orbit and
zoom, N/P or Tab/Shift+Tab cycle models, F cycles mob facing, Space toggles
the walk cycle, G toggles the ground grid, R resets, Esc quits.

For headless snapshots (the window is not needed):

```bash
SDL_VIDEODRIVER=dummy python3 tools/model-viewer/viewer.py \
    --snapshot models.png --all
SDL_VIDEODRIVER=dummy python3 tools/model-viewer/viewer.py \
    --snapshot pig.png --model pig --yaw -25 --pitch -12
```

Requires Python 3 and `pygame` (`python3 -m pip install pygame`).
