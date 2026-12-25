#!/usr/bin/env python3
# Copyright (c) 2024-2026 Christian Moeller
# SPDX-License-Identifier: MIT
"""Draw the icon of the game Forger and export it for other platforms.

The motif is the first letter of the game's logo (apps/forger/src/logo.rs):
stone blocks that glow towards the foot, with grass on their upper edges.

  forger_icon.py          write the two drawings of the catalogue and all
                          files in assets/platform-icons/forger

Run `tools/icons.py build` afterwards for the .ico file of anyOS.
"""
import io
import random
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import icons

LETTER = ("11111", "11111", "11000", "11110", "11110", "11000", "11000")
OUT = icons.ROOT / "assets" / "platform-icons" / "forger"
TILE = ("M5.500 24C5.500 9.500 10 5 24.500 5H39.500C54 5 58.500 9.500 58.500 24V39"
        "C58.500 53.500 54 58 39.500 58H24.500C10 58 5.500 53.500 5.500 39z")
# One block to the right, down and back, in units of the drawing.
RIGHT, DOWN, BACK = (5.05, 0.95), (0, 5.45), (7.4, -4.3)
CORNER = (15.9, 13.7)
HEAT = [(0, (150, 150, 158)), (0.24, (171, 138, 128)), (0.45, (232, 116, 52)),
        (0.72, (255, 152, 42)), (1, (255, 218, 84))]


def filled(x, y):
    return 0 <= y < 7 and 0 <= x < 5 and LETTER[y][x] == "1"


def heat(at):
    for (a, low), (b, high) in zip(HEAT, HEAT[1:]):
        if at <= b:
            part = (at - a) / (b - a)
            return tuple(l + (h - l) * part for l, h in zip(low, high))
    return HEAT[-1][1]


def color(rgb, light=1.0):
    # Shade turns to red, otherwise yellow would look green.
    rgb = [c * min(1, light) ** power for c, power in zip(rgb, (-0.15, 0.25, 0.4))] if light < 1 and rgb[0] > rgb[1] * 1.1 else rgb
    return "#%02x%02x%02x" % tuple(max(0, min(255, round(c * light))) for c in rgb)


def point(x, y, z=0.0):
    return tuple(CORNER[i] + RIGHT[i] * x + DOWN[i] * y + BACK[i] * z for i in (0, 1))


def shape(points, fill):
    path = "L".join("%.2f %.2f" % point(*p) for p in points)
    # The hairline closes the gaps that smoothing leaves between neighbours.
    return f'<path d="M{path}z" fill="{fill}" stroke="{fill}" stroke-width="0.12" stroke-linejoin="round"/>\n'


def letter():
    """The letter from its far parts to its near ones."""
    rnd = random.Random(7)
    out = ""
    cells = [(x, y) for x in range(5) for y in range(6, -1, -1) if filled(x, y)]
    for x, y in cells:
        if not filled(x + 1, y):
            base = heat((y + 0.5) / 7)
            for z in (0.5, 0):
                tone = (0.40 if z else 0.47) + rnd.uniform(-0.03, 0.03)
                out += shape([(x + 1, y, z), (x + 1, y, z + .5), (x + 1, y + 1, z + .5), (x + 1, y + 1, z)],
                             color(base, tone))
        if not filled(x, y - 1):
            for z in (0.5, 0):
                green = (104, 178, 62) if (x + (z > 0)) % 2 else (118, 194, 70)
                out += shape([(x, y, z), (x + 1, y, z), (x + 1, y, z + .5), (x, y, z + .5)], color(green))
    for x, y in cells:
        tone = 1 + rnd.uniform(-0.07, 0.07)
        out += shape([(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)], color(heat((y + 0.5) / 7), tone))
        # Lit above and to the left, darker below and to the right.
        e = 0.13
        light, dark = color(heat((y + 0.2) / 7), tone * 1.17), color(heat((y + 0.8) / 7), tone * 0.80)
        out += shape([(x, y), (x + 1, y), (x + 1 - e, y + e), (x + e, y + e), (x + e, y + 1 - e), (x, y + 1)], light)
        out += shape([(x + 1, y), (x + 1, y + 1), (x, y + 1), (x + e, y + 1 - e), (x + 1 - e, y + 1 - e), (x + 1 - e, y + e)], dark)
    for x, y in cells:
        if not filled(x, y - 1):
            # Grass hangs over the edge in steps.
            steps = [0.42, 0.26, 0.5, 0.32] if x % 2 else [0.3, 0.52, 0.28, 0.44]
            edge = [(x, y), (x + 1, y)]
            for i in range(3, -1, -1):
                edge += [(x + (i + 1) / 4, y + steps[i]), (x + i / 4, y + steps[i])]
            out += shape(edge, "#5da63a")
            out += shape([(x, y), (x + 1, y), (x + 1, y + .1), (x, y + .1)], "#8ed65a")
    return out


def background():
    out = '<path d="M0 0H64V64H0z" fill="url(#tileforge)"/>\n'
    out += '<path d="M-6 47a38 27 0 1 0 76 0a38 27 0 1 0-76 0" fill="url(#forgeglow)"/>\n'
    for x, y, size, alpha in ((11, 31, 1.7, .8), (49.5, 40.5, 2.1, .95), (52, 31.5, 1.5, .7), (42, 48.5, 1.6, .9),
                              (10.5, 45, 1.3, .7), (50.5, 49, 1.3, .8), (48, 33.5, 1.1, .6)):
        out += f'<path d="M{x} {y}h{size}v{size}h-{size}z" fill="#ffd27a" fill-opacity="{alpha}"/>\n'
    return out


def small():
    out = ('<path d="M1 5Q1 1 5 1H11Q15 1 15 5V11Q15 15 11 15H5Q1 15 1 11z" fill="url(#tileforge)"/>\n')
    out += '<path d="M12 4h1v3h-1zM7 7h5V7h1v0h-6zM11 8h1v3h-1zM7 11h4v0h1v0H7zM7 11h1v3h-1z" fill="#2a1a18"/>\n'
    for y, h, wide, fill in ((3, 1, 8, "#74c044"), (4, 1, 8, "#b3a5a3"), (5, 1, 8, "#d8845a"), (6, 1, 3, "#ec7a34"),
                             (7, 1, 7, "#74c044"), (8, 2, 7, "#ff9128"), (10, 2, 3, "#ffb03c"), (12, 1, 3, "#ffd35a")):
        out += f'<path d="M4 {y}h{wide}v{h}h-{wide}z" fill="{fill}"/>\n'
    return out


def svg(body, box="0 0 64 64"):
    text = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}">\n{body}</svg>\n'
    return icons.synced(text, icons.palette())


def picture(text, size, opaque=False):
    from PIL import Image

    data = subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size)], check=True,
                          input=text.encode(), stdout=subprocess.PIPE).stdout
    image = Image.open(io.BytesIO(data)).convert("RGBA")
    return image.convert("RGB") if opaque else image


def main():
    tile = (f'<clipPath id="tile"><path d="{TILE}"/></clipPath>\n'
            f'<path d="{TILE}" transform="translate(0 1.100)" fill="#0a1020" fill-opacity="0.180"/>\n'
            f'<g clip-path="url(#tile)">\n{background()}{letter()}</g>\n'
            f'<path d="{TILE}" fill="none" stroke="url(#rim)" stroke-width="0.800"/>\n')
    (icons.SRC / "apps" / "forger.svg").write_text(svg(tile))
    (icons.SRC / "apps" / "forger.small.svg").write_text(svg(small(), "0 0 16 16"))

    OUT.mkdir(parents=True, exist_ok=True)
    # Without the margin of the tile. The system cuts its own shape.
    full = svg(background() + letter(), "5.5 5 53 53")
    picture(full, 1024, True).save(OUT / "macos-ios-1024.png", optimize=True)
    (OUT / "linux.svg").write_text(svg(tile))
    picture(svg(tile), 512).save(OUT / "linux-512.png", optimize=True)
    (OUT / "windows.ico").write_bytes(icons.ico("apps/forger"))
    # Android shows 72 of 108 points and may cut a circle of 66 from them.
    picture(svg(background(), "5.5 5 53 53"), 432, True).save(OUT / "android-background.png", optimize=True)
    picture(svg(letter(), "-10.4 -10.9 85 85"), 432).save(OUT / "android-foreground.png", optimize=True)


if __name__ == "__main__":
    main()
