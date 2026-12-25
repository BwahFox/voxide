#!/usr/bin/env python3
"""Model viewer for Voxide Deluxe's cuboid mob and held-block models.

The box recipes here mirror game/src/main.rs (`render_mob`, `render_dragon`,
`held_model`, `mob_color`, `mob::dims`, `mob::is_flyer`) at the time of writing,
in world units (one block = 64 units; held models use 1/16-block units).
The PS1 species pass (spider/creeper/chicken/flyer/detail boxes) is mirrored
here so silhouettes can be checked without booting the console build.

Run interactively:
    python3 tools/model-viewer/viewer.py

Controls:
    Left/Right arrows or A/D   rotate
    Up/Down arrows or W/S      pitch
    Mouse drag / wheel         rotate / zoom
    N or P (Tab / Shift+Tab)   next / previous model
    F                           cycle facing (front side of mobs)
    Space                       toggle walk animation
    K                           toggle sitting wolf loaf pose
    G                           toggle grid
    R                           reset camera
    Esc                         quit

Headless snapshot (for testing / contact sheets):
    SDL_VIDEODRIVER=dummy python3 tools/model-viewer/viewer.py \
        --snapshot out.png --model pig
"""

from __future__ import annotations

import argparse
import math
import os
import sys

try:
    import pygame
except ImportError as exc:  # pragma: no cover
    print("This viewer needs pygame: python3 -m pip install pygame", file=sys.stderr)
    raise SystemExit(1) from exc

BLOCK = 64.0
WIDTH, HEIGHT = 960, 720

# mob kinds (must match game/src/mob.rs)
PIG, COW, SHEEP, CHICKEN = 0, 1, 2, 3
ZOMBIE, SKELETON, SAPPER, SPIDER = 4, 5, 6, 7
DRAGON, WRAITH, WOLF, VILLAGER = 8, 9, 10, 11
EMBER, WAILER, CHARRED_SK = 12, 13, 14

MOB_NAMES = {
    PIG: "PIG", COW: "COW", SHEEP: "SHEEP", CHICKEN: "CHICKEN",
    ZOMBIE: "ZOMBIE", SKELETON: "SKELETON", SAPPER: "SAPPER",
    SPIDER: "SPIDER", WRAITH: "WRAITH", WOLF: "WOLF",
    VILLAGER: "VILLAGER", EMBER: "EMBER", WAILER: "WAILER",
    CHARRED_SK: "CHARRED SK", DRAGON: "VOID DRAGON",
}

# game/src/mob.rs dims(): (half-width, height) in world units
MOB_DIMS = {
    DRAGON: (160, 112), WRAITH: (14, 116), EMBER: (16, 56),
    WAILER: (56, 56), CHARRED_SK: (14, 96), WOLF: (14, 46),
    VILLAGER: (16, 80), CHICKEN: (12, 40), SPIDER: (28, 36),
    PIG: (16, 56), SHEEP: (16, 56), COW: (18, 70),
}
DEFAULT_DIMS = (16, 80)

# game/src/main.rs mob_color()
MOB_COLOR = {
    PIG: (236, 150, 160), COW: (96, 64, 42), SHEEP: (220, 220, 214),
    CHICKEN: (236, 232, 200), ZOMBIE: (66, 132, 74),
    SKELETON: (200, 200, 204), SAPPER: (54, 168, 64),
    WRAITH: (18, 18, 24), EMBER: (240, 176, 40),
    WAILER: (222, 222, 218), CHARRED_SK: (44, 46, 42),
    WOLF: (206, 202, 196), VILLAGER: (140, 106, 78),
    SPIDER: (44, 44, 50),
}

BIPEDS = {ZOMBIE, SKELETON, WRAITH, VILLAGER, CHARRED_SK}
FLYERS = {DRAGON, EMBER, WAILER}

# Mob face palettes (game/src/tex.rs palette_for): 0..3 skin ramp, 4 accent,
# 5..8 features. Heads use the full 16x16 face tile on the facing side and the
# body uses the shared T_HIDE mottle tile through the same palette's 0..3 ramp.
FACE_PALETTES = {
    PIG: [(238, 152, 160), (228, 138, 148), (214, 120, 132), (246, 168, 176),
          (196, 100, 116), (255, 255, 255), (30, 30, 40), (160, 60, 80), (120, 40, 60)],
    COW: [(96, 64, 42), (84, 54, 36), (72, 46, 30), (110, 76, 52), (230, 226, 218),
          (255, 255, 255), (30, 26, 24), (214, 160, 150), (170, 110, 104)],
    SHEEP: [(226, 222, 214), (214, 208, 198), (200, 192, 180), (238, 234, 228),
            (182, 172, 158), (255, 255, 255), (40, 36, 34), (216, 186, 170), (150, 140, 130)],
    CHICKEN: [(240, 236, 226), (228, 222, 210), (214, 206, 192), (250, 248, 242),
              (190, 182, 168), (255, 255, 255), (30, 30, 36), (228, 150, 40), (200, 60, 50)],
    ZOMBIE: [(70, 140, 80), (60, 124, 70), (50, 108, 60), (84, 156, 94), (40, 90, 50),
             (36, 60, 40), (20, 34, 24), (90, 170, 100), (28, 46, 32)],
    SKELETON: [(198, 198, 202), (184, 184, 190), (168, 168, 176), (214, 214, 218),
               (146, 146, 156), (60, 60, 68), (36, 36, 44), (228, 228, 232), (90, 90, 100)],
    SAPPER: [(58, 178, 68), (48, 158, 58), (40, 140, 50), (70, 196, 80), (32, 120, 42),
             (24, 54, 28), (12, 30, 16), (84, 214, 94), (20, 44, 24)],
    SPIDER: [(46, 42, 50), (40, 36, 44), (34, 30, 38), (54, 50, 58), (26, 24, 30),
             (170, 30, 34), (210, 50, 54), (120, 20, 24), (14, 12, 16)],
    EMBER: [(250, 200, 60), (232, 170, 40), (206, 132, 24), (255, 232, 140),
            (180, 96, 16), (255, 255, 255), (40, 20, 0), (255, 120, 20), (120, 50, 0)],
    WAILER: [(226, 226, 222), (206, 206, 202), (182, 182, 178), (244, 244, 240),
             (160, 160, 156), (255, 255, 255), (180, 30, 30), (120, 20, 20), (60, 10, 10)],
    CHARRED_SK: [(58, 60, 56), (46, 48, 44), (34, 36, 32), (78, 80, 74), (24, 26, 22),
                 (200, 200, 196), (10, 10, 10), (120, 20, 20), (60, 60, 56)],
    WRAITH: [(20, 20, 26), (16, 16, 22), (12, 12, 18), (26, 26, 32), (8, 8, 12),
             (196, 84, 220), (228, 140, 240), (150, 60, 180), (6, 6, 8)],
    VILLAGER: [(150, 116, 86), (134, 102, 74), (118, 88, 64), (168, 132, 100),
               (96, 70, 50), (72, 50, 34), (52, 36, 24), (186, 150, 116), (40, 28, 18)],
    WOLF: [(206, 202, 196), (188, 184, 178), (168, 164, 158), (226, 222, 216),
           (140, 136, 130), (60, 56, 52), (34, 32, 30), (236, 180, 80), (20, 18, 16)],
}


def tex_hash(x, y, s):
    """game/src/tex.rs hash(): wrapping 32-bit mix."""
    v = (x * 374761393 + y * 668265263 + s * 362437) & 0xFFFFFFFF
    v ^= v >> 13
    v = (v * 1274126177) & 0xFFFFFFFF
    return (v ^ (v >> 16)) & 0xFFFFFFFF


def rect(x, y, x0, y0, x1, y1):
    return x0 <= x <= x1 and y0 <= y <= y1


def mob_face_index(kind, x, y):
    """game/src/tex.rs mob_face(): palette index of the 16x16 face texel."""
    if kind == PIG:
        if rect(x, y, 6, 10, 6, 11) or rect(x, y, 9, 10, 9, 11):
            return 8
        if rect(x, y, 5, 9, 10, 12):
            return 3
        if rect(x, y, 4, 8, 11, 13):
            return 7
        if rect(x, y, 4, 4, 4, 6) or rect(x, y, 11, 4, 11, 6):
            return 6
        if rect(x, y, 2, 4, 4, 6) or rect(x, y, 11, 4, 13, 6):
            return 5
    elif kind == COW:
        if rect(x, y, 5, 11, 5, 12) or rect(x, y, 10, 11, 10, 12):
            return 8
        if rect(x, y, 3, 9, 12, 15):
            return 7
        if rect(x, y, 4, 4, 4, 6) or rect(x, y, 11, 4, 11, 6):
            return 6
        if rect(x, y, 2, 4, 4, 6) or rect(x, y, 11, 4, 13, 6):
            return 5
        if rect(x, y, 0, 0, 15, 3):
            return 4
    elif kind == SHEEP:
        if rect(x, y, 7, 10, 8, 12):
            return 8
        if rect(x, y, 4, 6, 5, 8) or rect(x, y, 10, 6, 11, 8):
            return 6
        if rect(x, y, 3, 3, 12, 12):
            return 7
    elif kind == CHICKEN:
        if rect(x, y, 6, 10, 9, 12):
            return 8
        if rect(x, y, 6, 6, 9, 9):
            return 7
        if rect(x, y, 3, 3, 5, 5) or rect(x, y, 10, 3, 12, 5):
            return 6
    elif kind == ZOMBIE:
        if rect(x, y, 6, 13, 7, 13):
            return 8
        if rect(x, y, 6, 10, 9, 12):
            return 5
        if rect(x, y, 2, 5, 5, 7) or rect(x, y, 10, 5, 13, 7):
            return 6
    elif kind == SKELETON:
        if 12 <= y <= 13 and 4 <= x < 12 and x % 2 == 0:
            return 8
        if rect(x, y, 3, 12, 12, 13):
            return 5
        if rect(x, y, 7, 8, 8, 10):
            return 5
        if rect(x, y, 2, 4, 5, 7) or rect(x, y, 10, 4, 13, 7):
            return 6
    elif kind == SAPPER:
        if rect(x, y, 6, 12, 9, 12):
            return 5
        if rect(x, y, 4, 9, 11, 9):
            return 8
        if rect(x, y, 4, 10, 5, 14) or rect(x, y, 10, 10, 11, 14):
            return 6
        if rect(x, y, 6, 8, 9, 11):
            return 6
        if rect(x, y, 2, 3, 6, 7) or rect(x, y, 9, 3, 13, 7):
            return 6
    elif kind == EMBER:
        if rect(x, y, 5, 5, 6, 7) or rect(x, y, 9, 5, 10, 7):
            return 6
        if rect(x, y, 6, 10, 9, 11):
            return 7
        if x < 3 or x > 12 or y < 3 or y > 12:
            return 4
        return 3
    elif kind == WAILER:
        if rect(x, y, 3, 5, 5, 6) or rect(x, y, 10, 5, 12, 6):
            return 6
        if rect(x, y, 5, 10, 10, 11):
            return 7
        return 0
    elif kind == CHARRED_SK:
        if rect(x, y, 4, 5, 6, 7) or rect(x, y, 9, 5, 11, 7):
            return 6
        if rect(x, y, 6, 10, 9, 10) or rect(x, y, 6, 12, 9, 12):
            return 6
        if rect(x, y, 7, 8, 8, 9):
            return 4
        if rect(x, y, 2, 2, 13, 14):
            return tex_hash(x, y, 74) % 2
        return 4
    elif kind == WRAITH:
        if rect(x, y, 1, 6, 6, 8) or rect(x, y, 9, 6, 14, 8):
            return 5
        if rect(x, y, 2, 7, 5, 7) or rect(x, y, 10, 7, 13, 7):
            return 6
        if rect(x, y, 6, 6, 9, 8):
            return 4
        if rect(x, y, 0, 0, 15, 2):
            return 2
        return tex_hash(x, y, 71) % 3
    elif kind == VILLAGER:
        if rect(x, y, 6, 6, 9, 12):
            return 5
        if rect(x, y, 6, 11, 9, 12):
            return 6
        if rect(x, y, 2, 4, 5, 5) or rect(x, y, 10, 4, 13, 5):
            return 8
        if rect(x, y, 3, 6, 4, 7) or rect(x, y, 11, 6, 12, 7):
            return 6
        if rect(x, y, 0, 0, 15, 2):
            return 4
        return tex_hash(x, y, 72) % 4
    elif kind == WOLF:
        if rect(x, y, 4, 6, 4, 6) or rect(x, y, 11, 6, 11, 6):
            return 7
        if rect(x, y, 4, 6, 5, 7) or rect(x, y, 10, 6, 11, 7):
            return 6
        if rect(x, y, 1, 1, 2, 3) or rect(x, y, 13, 1, 14, 3):
            return 5
        if rect(x, y, 0, 0, 3, 4) or rect(x, y, 12, 0, 15, 4):
            return 6
        if rect(x, y, 7, 11, 8, 12):
            return 6
        if rect(x, y, 6, 13, 9, 13):
            return 5
        if rect(x, y, 6, 10, 9, 14):
            return 3
        return tex_hash(x, y, 73) % 3
    elif kind == SPIDER:
        if rect(x, y, 4, 10, 11, 11):
            return 8
        if rect(x, y, 7, 7, 8, 8):
            return 5
        if rect(x, y, 5, 4, 6, 5) or rect(x, y, 9, 4, 10, 5):
            return 6
        if rect(x, y, 2, 5, 3, 6) or rect(x, y, 12, 5, 13, 6):
            return 5
    # Skin base with a subtle 2x2 dither so the face isn't flat.
    c = x // 2 + y // 2
    if c % 3 == 1:
        return 1
    if c % 3 == 2 and (x + y) % 2 == 0:
        return 3
    return 0


def hide_index(x, y):
    """game/src/tex.rs T_HIDE: soft hide mottle over skin indices 0..3."""
    c = x // 2 + y // 2
    hn = tex_hash(x, y, 31) % 8
    if hn == 0:
        return 2
    if c % 3 == 1 or hn == 1:
        return 1
    if c % 3 == 2 and (x + y) % 2 == 0:
        return 3
    return 0


def face_color(kind, ix, iy):
    pal = FACE_PALETTES.get(kind, FACE_PALETTES[SPIDER])
    return pal[mob_face_index(kind, ix, iy) % len(pal)]


def hide_color(kind, ix, iy):
    pal = FACE_PALETTES.get(kind, FACE_PALETTES[SPIDER])
    return pal[hide_index(ix, iy) % 4]


# held block models: (x0,x1,y0,y1,z0,z1) in 1/16 block units, from main.rs held_model
HELD_MODELS = [
    ("HELD CUBE", [(0, 16, 0, 16, 0, 16)], (176, 140, 88)),
    ("HELD SLAB", [(0, 16, 0, 8, 0, 16)], (176, 140, 88)),
    ("HELD STAIRS", [(0, 16, 0, 8, 0, 16), (0, 16, 8, 16, 0, 8)], (176, 140, 88)),
    ("HELD FENCE", [(0, 6, 6, 9, 7, 9), (0, 6, 12, 15, 7, 9), (6, 10, 0, 16, 6, 10),
                    (10, 16, 6, 9, 7, 9), (10, 16, 12, 15, 7, 9)], (176, 140, 88)),
    ("HELD BED", [(0, 16, 0, 9, 0, 16)], (170, 70, 70)),
    ("HELD ENCHANT", [(0, 16, 0, 12, 0, 16)], (120, 100, 130)),
]


def scale_rgb(c, num, den):
    return tuple(int(v * num // den) for v in c)


def gait(walk, amp, antiphase):
    a = ((walk & 0xFF) << 4) + (2048 if antiphase else 0)
    return int(math.sin((a & 0x0FFF) / 4096.0 * math.tau) * amp)


def facing_axis(facing):
    # (face-normal dir, fx, fz): +Z, +X, -Z, -X
    return [(4, 0, 1), (0, 1, 0), (5, 0, -1), (1, -1, 0)][facing & 3]


def add_box(parts, x0, y0, z0, x1, y1, z1, color, face_dir=None, kind=None, role="solid", uv=None):
    if x1 < x0:
        x0, x1 = x1, x0
    if y1 < y0:
        y0, y1 = y1, y0
    if z1 < z0:
        z0, z1 = z1, z0
    parts.append({
        "x0": x0, "y0": y0, "z0": z0, "x1": x1, "y1": y1, "z1": z1,
        "color": color, "face_dir": face_dir, "kind": kind, "role": role,
        "uv": uv,
    })


def tdiv(a, b):
    """Integer division rounding toward zero, like Rust for these small values."""
    return -((-a) // b) if a < 0 else a // b


def _mp_scale(v):
    return (-1 if v < 0 else 1) * (abs(v) * 1024 // 1000)


def mp(fwd, side, hf, hs, y0, y1, rgb, pct):
    """One detail box in readable thousandths (mirrors Rust `mp`)."""
    return (_mp_scale(fwd), _mp_scale(side), _mp_scale(hf), _mp_scale(hs),
            _mp_scale(y0), _mp_scale(y1), rgb, pct)


def s1024(v, size):
    return (v * size + 512) >> 10


QUAD_SNOUT = mp(3000, 0, 315, 315, 630, 770, (0, 0, 0), 0x80)
QUAD_PIG = []
QUAD_COW = [
    mp(2250, -581, 150, 131, 910, 1030, (224, 214, 190), 0),
    mp(2250, 581, 150, 131, 910, 1030, (224, 214, 190), 0),
]
QUAD_SHEEP = [mp(0, 0, 1425, 950, 980, 1070, (236, 236, 230), 0)]
QUAD_WOLF = [
    QUAD_SNOUT,
    mp(2250, -413, 187, 169, 1000, 1140, (0, 0, 0), 68),
    mp(2250, 413, 187, 169, 1000, 1140, (0, 0, 0), 68),
    mp(-1950, 0, 280, 280, 750, 1000, (0, 0, 0), 68),
]
CHICKEN_PARTS = [
    mp(0, -1175, 750, 175, 450, 650, (0, 0, 0), 86),
    mp(0, 1175, 750, 175, 450, 650, (0, 0, 0), 86),
    mp(1970, 0, 133, 133, 600, 780, (230, 180, 40), 0),
    mp(1570, 0, 60, 60, 500, 620, (200, 40, 40), 0),
]


def add_facing_box(parts, x, z, fx, fz, fwd, side, hf, hs, y0, y1, color,
                   role="solid", face_dir=None, kind=None, uv=None):
    px = x + fx * fwd - fz * side
    pz = z + fz * fwd + fx * side
    ax, az = abs(fx), abs(fz)
    hx = ax * hf + az * hs
    hz = az * hf + ax * hs
    add_box(parts, px - hx, y0, pz - hz, px + hx, y1, pz + hz, color,
            face_dir=face_dir, kind=kind, role=role, uv=uv)


def emit_mob_parts(parts, x, z, fx, fz, fdir, hw, h, y_shift, table, base, kind=None):
    for fwd, side, hf, hs, y0, y1, rgb, pct in table:
        textured = bool(pct & 0x80)
        col = scale_rgb(base, pct & 0x7F, 100) if pct else rgb
        if textured:
            # Snout face shows the muzzle region of the species' face tile.
            uv = {COW: (3, 9, 13, 16), WOLF: (5, 9, 11, 15)}.get(kind, (4, 8, 12, 14))
            add_facing_box(
                parts, x, z, fx, fz,
                s1024(fwd, hw), s1024(side, hw), s1024(hf, hw), s1024(hs, hw),
                y_shift + s1024(y0, h), y_shift + s1024(y1, h),
                base, role="head", face_dir=fdir, kind=kind, uv=uv,
            )
        else:
            add_facing_box(
                parts, x, z, fx, fz,
                s1024(fwd, hw), s1024(side, hw), s1024(hf, hw), s1024(hs, hw),
                y_shift + s1024(y0, h), y_shift + s1024(y1, h),
                col,
            )


def mob_parts(kind, walk, facing, sit=False):
    if kind == DRAGON:
        return dragon_parts()
    hw, h = MOB_DIMS.get(kind, DEFAULT_DIMS)
    base = MOB_COLOR.get(kind, MOB_COLOR[SPIDER])
    legc = scale_rgb(base, 72, 100)
    legs = kind not in FLYERS
    fdir, fx, fz = facing_axis(facing)
    parts = []
    x = y = z = 0
    if kind in BIPEDS:
        leg_h = h * 3 // 8
        lw = hw // 2
        sw = gait(walk, hw, False) if legs else 0
        if legs:
            ax, az = fx * sw, fz * sw
            add_box(parts, x - hw + ax, y, z - lw + az, x + ax, y + leg_h, z + lw + az, legc)
            add_box(parts, x - ax, y, z - lw - az, x + hw - ax, y + leg_h, z + lw - az, legc)
        body_y0 = y + leg_h if legs else y
        body_y1 = y + h * 13 // 16
        add_box(parts, x - hw, body_y0, z - lw, x + hw, body_y1, z + lw, base, role="body", kind=kind)
        aw = hw // 3
        arm_y1 = body_y1 - h // 16
        arm_y0 = arm_y1 - h * 5 // 16
        zom = kind == ZOMBIE
        ox, oz = (fx * hw, fz * hw) if zom else (0, 0)
        asw = 0 if zom else -sw
        add_box(parts, x - hw - aw * 2 + ox, arm_y0, z - aw + oz + fz * asw,
                x - hw + ox, arm_y1, z + aw + oz + fz * asw, legc)
        add_box(parts, x + hw + ox, arm_y0, z - aw + oz - fz * asw,
                x + hw + aw * 2 + ox, arm_y1, z + aw + oz - fz * asw, legc)
        hh = hw * 3 // 4
        add_box(parts, x - hh, body_y1, z - hh, x + hh, y + h, z + hh, base,
                face_dir=fdir, kind=kind, role="head")
    elif kind == SAPPER:
        # Four short corner legs, tall trunk and big head.
        leg_h = h // 4
        lw = hw // 3
        f = hw - lw
        if legs:
            s1 = gait(walk, hw // 3, False)
            s2 = gait(walk, hw // 3, True)
            for k in range(4):
                front = 1 if k < 2 else -1
                right = 1 if k % 2 == 0 else -1
                sw = s1 if (front > 0) == (right > 0) else s2
                add_facing_box(parts, x, z, fx, fz, front * f + sw, right * f,
                               lw, lw, y, y + leg_h, legc)
        body_y0 = y + leg_h if legs else y
        body_y1 = y + h * 2 // 3
        add_facing_box(parts, x, z, fx, fz, 0, 0, hw, hw, body_y0, body_y1, base,
                       role="body", kind=kind)
        hh = hw * 3 // 4
        add_facing_box(parts, x, z, fx, fz, 0, 0, hh, hh, body_y1, y + h, base,
                       role="head", face_dir=fdir, kind=kind)
    elif kind == CHICKEN:
        leg_h = h * 7 // 20
        lw = hw // 4
        leg_col = (226, 190, 50)
        if legs:
            s = gait(walk, hw // 4, False)
            side = hw * 2 // 5
            for k in (-1, 1):
                sw = s if k < 0 else -s
                add_facing_box(parts, x, z, fx, fz, sw, k * side, lw, lw,
                               y, y + leg_h, leg_col)
        body_y0 = y + leg_h if legs else y
        body_y1 = y + h * 3 // 4
        hf = hw + hw // 4
        add_facing_box(parts, x, z, fx, fz, 0, 0, hf, hw, body_y0, body_y1, base,
                       role="body", kind=kind)
        hh = hw * 2 // 5
        hy0 = body_y1 - h // 4
        add_facing_box(parts, x, z, fx, fz, hf + hh * 4 // 5, 0, hh, hh,
                       hy0, hy0 + h * 2 // 5, base,
                       role="head", face_dir=fdir, kind=kind)
        emit_mob_parts(parts, x, z, fx, fz, fdir, hw, h, 0, CHICKEN_PARTS, base, kind)
    elif kind == SPIDER:
        body_col = (44, 36, 42)
        leg_col = (30, 26, 30)
        add_facing_box(parts, x, z, fx, fz, tdiv(-hw * 9, 20), 0,
                       hw * 13 // 20, hw * 11 // 20,
                       y + h // 6, y + h * 5 // 12, body_col)
        add_facing_box(parts, x, z, fx, fz, hw * 2 // 5, 0,
                       hw * 2 // 5, hw * 2 // 5,
                       y + h // 7, y + h // 3, base,
                       role="head", face_dir=fdir, kind=kind)
        if legs:
            for k in range(4):
                along = tdiv((k * 2 - 3) * hw, 6)
                reach = hw * 19 // 20 + (hw // 4 if k in (1, 2) else 0)
                inner = hw * 2 // 5
                side_c = inner + reach // 2
                half = reach // 2
                for s in (-1, 1):
                    add_facing_box(parts, x, z, fx, fz, along, s * side_c,
                                   hw // 10, half, y + h // 8, y + h // 3, leg_col)
    elif kind in FLYERS:
        bob = gait(walk, h // 12, False)
        body_y0 = y + h // 4 + bob
        body_y1 = y + h * 3 // 4 + bob
        add_facing_box(parts, x, z, fx, fz, 0, 0,
                       hw * 9 // 10, hw * 7 // 10, body_y0, body_y1, base,
                       role="body", kind=kind)
        wing = scale_rgb(base, 78, 100)
        flare = 21 if kind == WAILER else 17
        inner = hw * 6 // 10
        outer = hw * flare // 10
        side_c = (inner + outer) // 2
        half = (outer - inner) // 2
        wing_y0 = y + h * 42 // 100 + bob
        wing_y1 = y + h * 60 // 100 + bob
        for s in (-1, 1):
            add_facing_box(parts, x, z, fx, fz, 0, s * side_c,
                           hw * 55 // 100, half, wing_y0, wing_y1, wing)
        hh = hw * 9 // 20
        add_facing_box(parts, x, z, fx, fz, hw, 0, hh, hh,
                       y + h * 40 // 100 + bob, y + h * 86 // 100 + bob, base,
                       role="head", face_dir=fdir, kind=kind)
    else:
        leg_h = h * 2 // 5
        lw = hw // 3
        body_hf = hw + hw // 2
        body_hs = hw
        sitting = bool(sit) and kind == WOLF
        if legs and not sitting:
            s1 = gait(walk, hw // 2, False)
            s2 = gait(walk, hw // 2, True)
            f = body_hf - lw
            sd = hw - lw
            for k in range(4):
                front = 1 if k < 2 else -1
                right = 1 if k % 2 == 0 else -1
                sw = s1 if (front > 0) == (right > 0) else s2
                add_facing_box(parts, x, z, fx, fz, front * f + sw, right * sd,
                               lw, lw, y, y + leg_h, legc)
        body_y0 = y + leg_h if legs and not sitting else y
        body_y1 = y + h * 3 // 4 if sitting else y + h
        add_facing_box(parts, x, z, fx, fz, 0, 0, body_hf, body_hs,
                       body_y0, body_y1, base, role="body", kind=kind)
        if sitting:
            add_facing_box(parts, x, z, fx, fz, -(body_hf + hw * 3 // 5), 0,
                           hw * 3 // 10, hw * 3 // 10,
                           y, y + hw * 2 // 5, base)
        hh = hw * 3 // 4
        hy0 = body_y1 - h * 2 // 5
        hy1 = hy0 + h * 2 // 5
        head_fwd = body_hf + hh
        add_facing_box(parts, x, z, fx, fz, head_fwd, 0, hh, hh,
                       hy0, hy1, base, role="head", face_dir=fdir, kind=kind)
        table = {COW: QUAD_COW, SHEEP: QUAD_SHEEP, WOLF: QUAD_WOLF}.get(kind, QUAD_PIG)
        emit_mob_parts(parts, x, z, fx, fz, fdir, hw, h,
                       -(h // 4) if sitting else 0, table, base, kind)
    return parts


def dragon_parts():
    hw, h = 160, 112
    body = (34, 26, 44)
    dark = (22, 16, 30)
    wing = (30, 22, 40)
    eye = (200, 90, 240)
    parts = []
    add_box(parts, -hw // 2, 0, -hw, hw // 2, h * 2 // 3, hw // 2, body)
    add_box(parts, -hw // 4, h // 6, hw // 2, hw // 4, h // 2, hw * 3 // 2, dark)
    add_box(parts, -hw // 3, h // 3, -hw * 3 // 2, hw // 3, h, -hw, body)
    add_box(parts, -hw // 5, h // 3, -hw * 2, hw // 5, h * 2 // 3, -hw * 3 // 2, dark)
    add_box(parts, -hw * 2, h // 2, -hw // 2, -hw // 2, h * 2 // 3, hw // 2, wing)
    add_box(parts, hw // 2, h // 2, -hw // 2, hw * 2, h * 2 // 3, hw // 2, wing)
    add_box(parts, -hw // 4, h * 3 // 4, -hw * 3 // 2 - 2, -hw // 8, h * 7 // 8, -hw * 3 // 2, eye)
    add_box(parts, hw // 8, h * 3 // 4, -hw * 3 // 2 - 2, hw // 4, h * 7 // 8, -hw * 3 // 2, eye)
    return parts


def held_parts(index):
    _name, boxes, color = HELD_MODELS[index]
    parts = []
    for (x0, x1, y0, y1, z0, z1) in boxes:
        # convert 1/16-block units to world units; centre the model on the origin
        add_box(parts, x0 * 4 - 32, y0 * 4, z0 * 4 - 32,
                x1 * 4 - 32, y1 * 4, z1 * 4 - 32, color)
    return parts


# ---------------------------------------------------------------------------
# tiny software 3D renderer (perspective + painter's algorithm)

def normalize(v):
    l = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    return (v[0] / l, v[1] / l, v[2] / l) if l else (0.0, 0.0, 0.0)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def lerp(a, b, t):
    return (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t)


class Viewer:
    def __init__(self, screen, font, small_font):
        self.screen = screen
        self.font = font
        self.small_font = small_font
        self.index = 0
        self.yaw = -0.65
        self.pitch = -0.22
        self.zoom = 1.0
        self.facing = 0
        self.sit = False
        self.walk_on = True
        self.walk = 0.0
        self.show_grid = True
        self.dragging = False
        self.last_mouse = (0, 0)
        self.models = self.build_model_list()

    def build_model_list(self):
        names = [MOB_NAMES[k] for k in sorted(MOB_NAMES)]
        out = [("mob", k, n) for k, n in zip(sorted(MOB_NAMES), names)]
        out += [("held", i, n) for i, (n, _b, _c) in enumerate(HELD_MODELS)]
        return out

    def current_parts(self):
        kind, idx, name = self.models[self.index]
        if kind == "mob":
            return name, mob_parts(idx, int(self.walk), self.facing, self.sit), kind, idx
        return name, held_parts(idx), kind, idx

    def model_bounds(self, parts):
        xs = [p["x0"] for p in parts] + [p["x1"] for p in parts]
        ys = [p["y0"] for p in parts] + [p["y1"] for p in parts]
        zs = [p["z0"] for p in parts] + [p["z1"] for p in parts]
        return (min(xs), max(xs), min(ys), max(ys), min(zs), max(zs))

    def project(self, p, cam, target, dist, fov):
        # camera orbit around target, looking at target
        x, y, z = p[0] - cam[0], p[1] - cam[1], p[2] - cam[2]
        # camera basis (right, up, forward) built from orbit angles
        sy, cy = math.sin(self.yaw), math.cos(self.yaw)
        sp, cp = math.sin(self.pitch), math.cos(self.pitch)
        # camera position = target + dist*(cp*sin(yaw), -sp, cp*cos(yaw))
        # forward = normalize(target - cam)
        fwd = normalize(sub(target, cam))
        right = normalize(cross(fwd, (0.0, 1.0, 0.0)))
        if right == (0.0, 0.0, 0.0):
            right = (1.0, 0.0, 0.0)
        up = cross(right, fwd)
        cx = dot((x, y, z), right)
        cy2 = dot((x, y, z), up)
        cz = dot((x, y, z), fwd)
        if cz <= 0.05:
            return None
        f = (HEIGHT * 0.5) / math.tan(fov * 0.5)
        return (WIDTH * 0.5 + cx * f / cz, HEIGHT * 0.5 - cy2 * f / cz, cz)

    def camera(self, target, dist):
        sy, cy = math.sin(self.yaw), math.cos(self.yaw)
        sp, cp = math.sin(self.pitch), math.cos(self.pitch)
        return (target[0] + dist * cp * sy,
                target[1] - dist * sp,
                target[2] + dist * cp * cy)

    def face_vertices(self, p, d):
        """Return corners in TL, TR, BR, BL order viewed from outside the box."""
        x0, y0, z0, x1, y1, z1 = p["x0"], p["y0"], p["z0"], p["x1"], p["y1"], p["z1"]
        # face dirs: 0 +X, 1 -X, 2 +Y, 3 -Y, 4 +Z, 5 -Z
        if d == 0:   # +X
            return [(x1, y1, z1), (x1, y1, z0), (x1, y0, z0), (x1, y0, z1)]
        if d == 1:   # -X
            return [(x0, y1, z0), (x0, y1, z1), (x0, y0, z1), (x0, y0, z0)]
        if d == 2:   # +Y
            return [(x0, y1, z0), (x1, y1, z0), (x1, y1, z1), (x0, y1, z1)]
        if d == 3:   # -Y
            return [(x0, y0, z1), (x1, y0, z1), (x1, y0, z0), (x0, y0, z0)]
        if d == 4:   # +Z
            return [(x0, y1, z1), (x1, y1, z1), (x1, y0, z1), (x0, y0, z1)]
        # -Z
        return [(x1, y1, z0), (x0, y1, z0), (x0, y0, z0), (x1, y0, z0)]

    def face_shade(self, d):
        # Java-ish face shading
        return {2: 1.0, 4: 0.82, 5: 0.72, 0: 0.62, 1: 0.62, 3: 0.50}[d]

    def face_normal(self, d):
        return [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)][d]

    def render(self, surface, parts, name, meta, show_help=True):
        surface.fill((22, 24, 32))
        # subtle vignette / horizon gradient
        for y in range(HEIGHT):
            t = y / HEIGHT
            col = (int(18 + 14 * t), int(21 + 15 * t), int(30 + 18 * t))
            pygame.draw.line(surface, col, (0, y), (WIDTH, y))

        b = self.model_bounds(parts)
        cx, cz = (b[0] + b[1]) * 0.5, (b[4] + b[5]) * 0.5
        target = (cx, (b[2] + b[3]) * 0.5, cz)
        # Use a common world scale for ordinary mobs (up to 1.5 blocks) so a
        # chicken reads smaller than a pig/cow; huge models (dragon/Wailer)
        # still scale to fit the frame.
        size = max(b[1] - b[0], b[3] - b[2], b[5] - b[4], BLOCK * 3 // 2)
        dist = size * 2.5 / max(0.2, self.zoom)
        cam = self.camera(target, dist)
        fov = math.radians(42.0)
        focal = (HEIGHT * 0.5) / math.tan(fov * 0.5)

        def project(p):
            dx, dy, dz = p[0] - cam[0], p[1] - cam[1], p[2] - cam[2]
            fwd = normalize(sub(target, cam))
            right = normalize(cross(fwd, (0.0, 1.0, 0.0)))
            if right == (0.0, 0.0, 0.0):
                right = (1.0, 0.0, 0.0)
            up = cross(right, fwd)
            cx_ = dot((dx, dy, dz), right)
            cy_ = dot((dx, dy, dz), up)
            cz_ = dot((dx, dy, dz), fwd)
            if cz_ <= 0.05:
                return None
            return (WIDTH * 0.5 + cx_ * focal / cz_,
                    HEIGHT * 0.5 - cy_ * focal / cz_, cz_)

        # grid floor at y=0, in blocks
        if self.show_grid:
            span = max(2, int(math.ceil(max(b[1] - b[0], b[5] - b[4], BLOCK * 2) / BLOCK)) + 1)
            span = min(span, 6)
            for i in range(-span, span + 1):
                v = i * BLOCK
                for a, c in [((cx + v, 0, cz - span * BLOCK), (cx + v, 0, cz + span * BLOCK)),
                             ((cx - span * BLOCK, 0, cz + v), (cx + span * BLOCK, 0, cz + v))]:
                    p0, p1 = project(a), project(c)
                    if p0 and p1:
                        major = (i == 0)
                        col = (86, 98, 120) if major else (48, 56, 72)
                        pygame.draw.line(surface, col, p0[:2], p1[:2], 2 if major else 1)

        # gather all faces
        faces = []
        for p in parts:
            base = p["color"]
            for d in range(6):
                verts = self.face_vertices(p, d)
                # backface cull against camera
                n = self.face_normal(d)
                fc = ((verts[0][0] + verts[2][0]) * 0.5,
                      (verts[0][1] + verts[2][1]) * 0.5,
                      (verts[0][2] + verts[2][2]) * 0.5)
                if dot(n, sub(cam, fc)) <= 0:
                    continue
                proj = [project(v) for v in verts]
                if any(v is None for v in proj):
                    continue
                depth = sum(v[2] for v in proj) / 4.0
                shade = self.face_shade(d)
                # directional light from upper-left-front
                ldir = normalize((-0.4, 0.8, 0.6))
                light = max(0.0, min(1.0, dot(n, ldir))) * 0.35 + 0.65
                f = shade * light
                col = (max(0, min(255, int(base[0] * f))),
                       max(0, min(255, int(base[1] * f))),
                       max(0, min(255, int(base[2] * f))))
                is_face = (p["face_dir"] == d)
                faces.append((depth, [(v[0], v[1]) for v in proj], col, is_face, p, d, verts))
        faces.sort(key=lambda q: q[0], reverse=True)
        for _depth, poly, col, is_face, p, d, face_verts in faces:
            pygame.draw.polygon(surface, col, poly)
            # subtle edge
            edge = tuple(max(0, c - 26) for c in col)
            pygame.draw.lines(surface, edge, True, poly, 1)
            role = p["role"]
            if role == "body":
                self.draw_texture_face(surface, p, d, face_verts, project, self.face_shade(d), kind_texture=True)
            elif role == "head" and is_face and d in (0, 1, 4, 5):
                self.draw_texture_face(surface, p, d, face_verts, project, self.face_shade(d), kind_texture=False)

        # text overlay
        self.draw_hud(surface, name, meta, parts, show_help)
        return surface

    def draw_texture_face(self, surface, p, d, verts, project, shade, kind_texture):
        """Paint the game's 16x16 face or hide tile onto one box face."""
        tl, tr, br, bl = verts
        kind = p["kind"]

        def bil(u, v):
            top = lerp(tl, tr, u)
            bot = lerp(bl, br, u)
            return lerp(top, bot, v)

        def texel(ix, iy):
            if kind_texture:
                return hide_color(kind, ix, iy)
            return face_color(kind, ix, iy)

        # Directional face shading matches the game's face_tint ordering.
        light = shade
        us, vs, ue, ve = p.get("uv") or (0, 0, 16, 16)
        nw, nh = max(1, ue - us), max(1, ve - vs)
        for iy in range(nh):
            for ix in range(nw):
                c = texel(us + ix, vs + iy)
                col = (max(0, min(255, int(c[0] * light))),
                       max(0, min(255, int(c[1] * light))),
                       max(0, min(255, int(c[2] * light))))
                u0, u1 = ix / nw, (ix + 1) / nw
                v0, v1 = iy / nh, (iy + 1) / nh
                pts = [bil(u0, v0), bil(u1, v0), bil(u1, v1), bil(u0, v1)]
                proj = [project(q) for q in pts]
                if any(q is None for q in proj):
                    continue
                pygame.draw.polygon(surface, col, [(q[0], q[1]) for q in proj])

    def draw_hud(self, surface, name, meta, parts, show_help):
        title = self.font.render(name, True, (245, 245, 235))
        surface.blit(title, (24, 18))
        sub = meta + f"   BOXES: {len(parts)}   FACING: {'+Z +X -Z -X'.split()[self.facing]}"
        if self.sit:
            sub += "   SIT"
        surface.blit(self.small_font.render(sub, True, (180, 190, 205)), (24, 46))
        if show_help:
            lines = [
                "ARROWS / DRAG: rotate   WHEEL: zoom   N/P/TAB: model   F: facing",
                "SPACE: walk animation   K: sit wolf   G: grid   R: reset   ESC: quit",
            ]
            y = HEIGHT - 58
            for line in lines:
                surface.blit(self.small_font.render(line, True, (150, 160, 176)), (24, y))
                y += 22
        # model list hint
        idx = f"{self.index + 1}/{len(self.models)}"
        surface.blit(self.small_font.render(idx, True, (150, 160, 176)),
                     (WIDTH - 80, 20))


def snapshot(args):
    os.environ.setdefault("SDL_VIDEODRIVER", "dummy")
    pygame.init()
    pygame.font.init()
    screen = pygame.display.set_mode((WIDTH, HEIGHT))
    font = pygame.font.Font(None, 34)
    small = pygame.font.Font(None, 22)
    viewer = Viewer(screen, font, small)
    if args.model:
        target = args.model.lower()
        for i, (_kind, _idx, name) in enumerate(viewer.models):
            if name.lower().replace(" ", "") == target.replace(" ", "") or \
               (target == "held" and _kind == "held" and _idx == 0):
                viewer.index = i
                break
        else:
            print("unknown model; choose from: " + ", ".join(n for _, _, n in viewer.models))
            return 2
    if args.yaw is not None:
        viewer.yaw = math.radians(args.yaw)
    if args.pitch is not None:
        viewer.pitch = math.radians(args.pitch)
    if args.zoom is not None:
        viewer.zoom = args.zoom
    if args.facing is not None:
        viewer.facing = args.facing & 3
    viewer.sit = args.sit
    viewer.walk = args.walk
    name, parts, _kind, _idx = viewer.current_parts()
    if args.all:
        # contact sheet of every model
        cols = 4
        cell_w, cell_h = 480, 360
        sheet = pygame.Surface((cols * cell_w, ((len(viewer.models) + cols - 1) // cols) * cell_h))
        small2 = pygame.font.Font(None, 18)
        viewer.screen = pygame.Surface((WIDTH, HEIGHT))
        for i in range(len(viewer.models)):
            viewer.index = i
            viewer.walk = args.walk
            n, ps, _k, _ix = viewer.current_parts()
            viewer.render(viewer.screen, ps, n, "mob" if _k == "mob" else "held", show_help=False)
            cell = pygame.transform.smoothscale(viewer.screen, (cell_w, cell_h))
            sheet.blit(cell, ((i % cols) * cell_w, (i // cols) * cell_h))
        pygame.image.save(sheet, args.snapshot)
        print("wrote", args.snapshot)
        return 0
    viewer.render(screen, parts, name, "mob" if name not in [m[0] for m in HELD_MODELS] else "held")
    pygame.image.save(screen, args.snapshot)
    print("wrote", args.snapshot, "(" + name + ")")
    return 0


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--snapshot", help="render one frame to PNG and exit")
    ap.add_argument("--all", action="store_true", help="with --snapshot: render a contact sheet of all models")
    ap.add_argument("--model", help="model name for snapshot (e.g. pig, dragon, held)")
    ap.add_argument("--yaw", type=float, help="camera yaw in degrees for snapshot")
    ap.add_argument("--pitch", type=float, help="camera pitch in degrees for snapshot")
    ap.add_argument("--zoom", type=float, help="zoom factor for snapshot")
    ap.add_argument("--facing", type=int, help="facing 0..3 for snapshot")
    ap.add_argument("--walk", type=int, default=0, help="walk phase 0..255 for snapshot")
    ap.add_argument("--sit", action="store_true", help="show the sitting wolf loaf pose")
    args = ap.parse_args()
    if args.snapshot:
        raise SystemExit(snapshot(args))

    pygame.init()
    pygame.font.init()
    screen = pygame.display.set_mode((WIDTH, HEIGHT))
    pygame.display.set_caption("Voxide Deluxe - Model Viewer")
    font = pygame.font.Font(None, 34)
    small = pygame.font.Font(None, 22)
    viewer = Viewer(screen, font, small)
    clock = pygame.time.Clock()
    running = True
    while running:
        dt = clock.tick(60) / 1000.0
        if viewer.walk_on:
            viewer.walk = (viewer.walk + dt * 60.0) % 256.0
        for event in pygame.event.get():
            if event.type == pygame.QUIT:
                running = False
            elif event.type == pygame.KEYDOWN:
                if event.key == pygame.K_ESCAPE:
                    running = False
                elif event.key in (pygame.K_RIGHT, pygame.K_d):
                    viewer.index = (viewer.index + 1) % len(viewer.models)
                elif event.key in (pygame.K_LEFT, pygame.K_a):
                    viewer.index = (viewer.index - 1) % len(viewer.models)
                elif event.key in (pygame.K_n, pygame.K_TAB):
                    viewer.index = (viewer.index + 1) % len(viewer.models)
                elif event.key in (pygame.K_p,):
                    viewer.index = (viewer.index - 1) % len(viewer.models)
                elif event.key == pygame.K_f:
                    viewer.facing = (viewer.facing + 1) & 3
                elif event.key == pygame.K_SPACE:
                    viewer.walk_on = not viewer.walk_on
                elif event.key == pygame.K_g:
                    viewer.show_grid = not viewer.show_grid
                elif event.key == pygame.K_k:
                    viewer.sit = not viewer.sit
                elif event.key == pygame.K_r:
                    viewer.yaw, viewer.pitch, viewer.zoom, viewer.facing = -0.65, -0.22, 1.0, 0
                    viewer.sit = False
            elif event.type == pygame.MOUSEBUTTONDOWN:
                if event.button == 1:
                    viewer.dragging = True
                    viewer.last_mouse = event.pos
                elif event.button == 4:
                    viewer.zoom = min(5.0, viewer.zoom * 1.1)
                elif event.button == 5:
                    viewer.zoom = max(0.25, viewer.zoom / 1.1)
            elif event.type == pygame.MOUSEBUTTONUP:
                if event.button == 1:
                    viewer.dragging = False
            elif event.type == pygame.MOUSEMOTION and viewer.dragging:
                dx = event.pos[0] - viewer.last_mouse[0]
                dy = event.pos[1] - viewer.last_mouse[1]
                viewer.last_mouse = event.pos
                viewer.yaw += dx * 0.01
                viewer.pitch = max(-1.45, min(1.45, viewer.pitch + dy * 0.01))
        keys = pygame.key.get_pressed()
        if keys[pygame.K_UP] or keys[pygame.K_w]:
            viewer.pitch = min(1.45, viewer.pitch + dt * 1.5)
        if keys[pygame.K_DOWN] or keys[pygame.K_s]:
            viewer.pitch = max(-1.45, viewer.pitch - dt * 1.5)
        name, parts, kind, idx = viewer.current_parts()
        meta = "MOB"
        if kind == "mob":
            hw, h = MOB_DIMS.get(idx, DEFAULT_DIMS)
            meta = f"MOB   HW {hw}  H {h}"
        viewer.render(screen, parts, name, meta)
        pygame.display.flip()
    pygame.quit()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
