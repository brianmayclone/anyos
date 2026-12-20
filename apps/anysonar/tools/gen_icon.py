#!/usr/bin/env python3
"""Render the anySonar app icon to Icon.ico.

The icon mirrors the in-app radar (src/radar.rs + src/ui.rs): the same face
gradient, dark gap ring, light-catching metal bezel with tick marks, the four
cardinal markers, 5 range rings, 15/45 degree spokes, the additive cyan sweep
afterglow with a glowing beam, a pulsing center and device blips (cyan host,
teal router, red offline, one with a target lock).

Usage: gen_icon.py Icon.ico
"""
import math
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

S = 1024          # supersampled canvas, downscaled to 128
OUT = 128
C = S / 2

# Palette taken from src/ui.rs / src/radar.rs.
BG_TOP = (2, 8, 20)
BG_BOTTOM = (7, 30, 56)
FACE_IN = (14, 62, 110)
FACE_OUT = (3, 16, 34)
GAP = (2, 8, 18)
BEZEL_DARK = (40, 110, 170)
BEZEL_LIGHT = (170, 225, 250)
GRID = (70, 170, 240)
GRID_FAINT = (50, 130, 200)
TICK = (10, 40, 70)
MARKER = (90, 190, 245)
SWEEP_TINT = (80, 220, 255)
BEAM = (190, 245, 255)
CENTER = (120, 230, 255)
HOST = (110, 225, 255)
ROUTER = (120, 255, 200)
OFFLINE = (255, 90, 110)
LOCK = (200, 250, 255)

FACE_R = 352.0
GAP_W = 14.0
BEZEL_W = 34.0
SWEEP = math.radians(-52)        # beam direction (screen coords, y down)
TRAIL = math.radians(67)         # afterglow length, as TRAIL=760/4096 in-app


def mix(a, b, t):
    t = np.clip(t, 0.0, 1.0)[..., None]
    return np.array(a, float) * (1 - t) + np.array(b, float) * t


def over(dst, rgb, alpha):
    """Alpha-composite a color layer (HxWx3, HxW alpha 0..1) onto dst RGBA float."""
    a = np.clip(alpha, 0, 1)[..., None]
    dst[..., :3] = dst[..., :3] * (1 - a) + rgb * a
    dst[..., 3:] = dst[..., 3:] + (1 - dst[..., 3:]) * a


def pil_layer(draw_fn, blur=0):
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw_fn(ImageDraw.Draw(im))
    if blur:
        im = im.filter(ImageFilter.GaussianBlur(blur))
    arr = np.asarray(im).astype(float) / 255.0
    return arr[..., :3] * 255.0, arr[..., 3]


def composite(dst, layer):
    over(dst, layer[0], layer[1])


def add_light(dst, rgb, k):
    dst[..., :3] = np.minimum(255.0, dst[..., :3] + np.array(rgb, float) * k[..., None])


def main(dst_path: str) -> None:
    yy, xx = np.mgrid[0:S, 0:S].astype(float) + 0.5
    dx, dy = xx - C, yy - C
    dist = np.hypot(dx, dy)
    ang = np.arctan2(dy, dx)

    img = np.zeros((S, S, 4), float)

    # --- Rounded app tile with the app's background gradient. ---------------
    tile_mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(tile_mask).rounded_rectangle([24, 24, S - 24, S - 24], radius=220, fill=255)
    tmask = np.asarray(tile_mask).astype(float) / 255.0
    t = yy / S
    over(img, mix(BG_TOP, BG_BOTTOM, t), tmask)
    # Soft cyan halo behind the radar.
    halo = np.exp(-((dist - FACE_R) / 120.0) ** 2) * 0.22 * tmask
    add_light(img, (40, 150, 230), halo)

    # --- Radar face, gap and metallic bezel. --------------------------------
    face_a = np.clip(FACE_R + 0.5 - dist, 0, 1)
    over(img, mix(FACE_IN, FACE_OUT, (dist / FACE_R) ** 2), face_a)
    gap = (dist > FACE_R) & (dist < FACE_R + GAP_W)
    over(img, np.broadcast_to(np.array(GAP, float), (S, S, 3)), gap.astype(float))
    r0, r1 = FACE_R + GAP_W, FACE_R + GAP_W + BEZEL_W
    light = 0.55 + 0.45 * np.cos(ang + 2.3)
    edge = (dist - r0) / BEZEL_W
    bezel_col = mix(BEZEL_DARK, BEZEL_LIGHT, light * (1 - edge * 0.5))
    bezel_a = np.clip(dist - r0 + 0.5, 0, 1) * np.clip(r1 + 0.5 - dist, 0, 1)
    over(img, bezel_col, bezel_a)

    # Bezel tick marks (every 10 deg, long every 30 deg).
    def ticks(d):
        for deg in range(0, 360, 10):
            a = math.radians(deg - 90)
            long = deg % 30 == 0
            ra = r0 + 4
            rb = r0 + (BEZEL_W - 4 if long else BEZEL_W * 0.55)
            d.line([(C + ra * math.cos(a), C + ra * math.sin(a)),
                    (C + rb * math.cos(a), C + rb * math.sin(a))],
                   fill=TICK + (235,), width=7 if long else 4)
    composite(img, pil_layer(ticks))

    # --- Grid: rings and spokes, clipped to the face. -----------------------
    def grid(d):
        for k in range(1, 5):
            r = FACE_R * (k - 0.5) / 5 + FACE_R * 0.1
            d.ellipse([C - r, C - r, C + r, C + r], outline=GRID_FAINT + (40,), width=3)
        for k in range(1, 6):
            r = FACE_R * k / 5
            d.ellipse([C - r, C - r, C + r, C + r], outline=GRID + (165 if k == 5 else 110,),
                      width=7 if k == 5 else 5)
        for deg in range(0, 360, 15):
            a = math.radians(deg)
            strong = deg % 45 == 0
            d.line([(C, C), (C + FACE_R * math.cos(a), C + FACE_R * math.sin(a))],
                   fill=GRID + (105 if strong else 45,), width=5 if strong else 3)
    g_rgb, g_a = pil_layer(grid)
    over(img, g_rgb, g_a * (dist <= FACE_R))

    # Cardinal markers: triangles from the bezel pointing inward.
    def markers(d):
        for q in range(4):
            a = math.radians(q * 90 - 90)
            ca, sa = math.cos(a), math.sin(a)
            px, py = -sa, ca
            base, tip, half = FACE_R + 6, FACE_R - 70, 26
            d.polygon([(C + base * ca - px * half, C + base * sa - py * half),
                       (C + base * ca + px * half, C + base * sa + py * half),
                       (C + tip * ca, C + tip * sa)], fill=MARKER + (215,))
    composite(img, pil_layer(markers))

    # --- Sweep afterglow (additive, quadratic falloff like the app). --------
    delta = np.mod(SWEEP - ang, 2 * math.pi)
    f = np.clip(1 - delta / TRAIL, 0, 1)
    trail = (f ** 1.6 * 0.85) * (delta < TRAIL) * face_a
    add_light(img, SWEEP_TINT, trail)

    # Beam with glow.
    bx, by = C + FACE_R * math.cos(SWEEP), C + FACE_R * math.sin(SWEEP)
    composite(img, pil_layer(lambda d: d.line([(C, C), (bx, by)], fill=SWEEP_TINT + (200,), width=34), blur=16))
    composite(img, pil_layer(lambda d: d.line([(C, C), (bx, by)], fill=BEAM + (255,), width=10)))

    # --- Center: pulse ring, glow, dot. -------------------------------------
    composite(img, pil_layer(lambda d: d.ellipse([C - 58, C - 58, C + 58, C + 58], outline=CENTER + (120,), width=6)))
    composite(img, pil_layer(lambda d: d.ellipse([C - 40, C - 40, C + 40, C + 40], fill=CENTER + (200,)), blur=22))
    composite(img, pil_layer(lambda d: d.ellipse([C - 17, C - 17, C + 17, C + 17], fill=(230, 255, 255, 255))))

    # --- Blips: (angle deg, radius fraction, color, brightness, lock). ------
    blips = [
        (-68, 0.70, HOST, 1.0, True),      # just swept: brightest, locked
        (-100, 0.42, ROUTER, 0.85, False),
        (155, 0.62, HOST, 0.5, False),
        (60, 0.80, HOST, 0.45, False),
        (25, 0.38, OFFLINE, 0.6, False),
    ]
    for deg, rf, col, lit, lock in blips:
        a = math.radians(deg)
        x, y = C + FACE_R * rf * math.cos(a), C + FACE_R * rf * math.sin(a)
        gr = 34 + 26 * lit
        composite(img, pil_layer(lambda d: d.ellipse([x - gr, y - gr, x + gr, y + gr],
                                                     fill=col + (int(110 + 120 * lit),)), blur=18))
        core = tuple(int(c + (255 - c) * lit * 0.7) for c in col)
        cr = 13 + 9 * lit
        composite(img, pil_layer(lambda d: d.ellipse([x - cr, y - cr, x + cr, y + cr], fill=core + (255,))))
        if lock:
            def lockfn(d, x=x, y=y):
                d.ellipse([x - 44, y - 44, x + 44, y + 44], outline=LOCK + (220,), width=6)
                br, ln = 78, 28
                for sx, sy in ((-1, -1), (1, -1), (-1, 1), (1, 1)):
                    cx, cy = x + sx * br, y + sy * br
                    d.line([(cx, cy), (cx - sx * ln, cy)], fill=LOCK + (230,), width=7)
                    d.line([(cx, cy), (cx, cy - sy * ln)], fill=LOCK + (230,), width=7)
            composite(img, pil_layer(lockfn))

    # Keep everything inside the tile.
    img[..., 3] *= tmask
    rgba = np.dstack([np.clip(img[..., :3], 0, 255), np.clip(img[..., 3] * 255, 0, 255)])
    out = Image.fromarray(rgba.astype(np.uint8), "RGBA")
    out.resize((OUT, OUT), Image.LANCZOS).save(dst_path, sizes=[(OUT, OUT)], bitmap_format="bmp")


if __name__ == "__main__":
    main(sys.argv[1])
