#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check the silhouette in an unobstructed vkcube window or screen capture.

For a 500 x 500 window at (100, 100) on the desktop, run
    python3 tests/compat/vkcube_outline.py --box 100 100 600 600 verify-vkcube.png

A projected cube is convex. A dent may indicate a torn frame. The outline
alone cannot detect a change inside a face or locate the cause of a tear.
Keep the pointer and other windows clear. Exit 0 for no strong dent, 1
for a dent and 2 if any capture cannot be evaluated.
"""
import argparse
import json

from PIL import Image, ImageChops


def outline(image, box=None):
    """Report coordinates relative to the original capture."""
    x0, y0, x1, y1 = box if box is not None else (0, 0, *image.size)
    size = min(x1 - x0, y1 - y0)
    if size < 80 or x0 < 0 or y0 < 0 or x1 > image.width or y1 > image.height:
        raise ValueError("invalid window bounds")
    # Ignore rounded window corners. The background is grey in either linear
    # or sRGB format. Require a clear border on every side of the cube.
    pad = size // 25
    left, top = x0 + pad, y0 + pad
    area = image.crop((left, top, x1 - pad, y1 - pad)).convert("RGB")
    grey = area.getpixel((0, 0))
    if grey not in ((51, 51, 51), (124, 124, 124)):
        raise ValueError("unknown clear colour")
    r, g, b = ImageChops.difference(area, Image.new("RGB", area.size, grey)).split()
    mask = ImageChops.lighter(ImageChops.lighter(r, g), b).point([0] + [255] * 255)
    data = mask.tobytes()
    width = mask.width
    rows = []
    for y in range(mask.height):
        line = data[y * width:(y + 1) * width]
        a, b = line.find(b"\xff"), line.rfind(b"\xff")
        if a < 0:
            continue
        if a == 0 or b == width - 1 or y in (0, mask.height - 1):
            raise ValueError("foreground touches the border")
        if rows and rows[-1][0] != top + y - 1:
            raise ValueError("disconnected foreground")
        rows.append((top + y, left + a, left + b))
    if len(rows) < size // 4 or max(r - l + 1 for _, l, r in rows) < size // 4:
        raise ValueError("no large cube")

    # For each edge, bound its inward displacement from the midpoint of
    # adjacent rows. Pixel rounding alone can account for half a pixel.
    dents = []
    for (_, a, b), (y, l, r), (_, c, d) in zip(rows, rows[1:], rows[2:]):
        for side, inset in (("left", 2*l-a-c), ("right", b+d-2*r)):
            if inset >= 4:
                dents.append(dict(y=y, side=side, pixels=inset / 2))
    return dents


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--box", type=int, nargs=4, metavar=("LEFT", "TOP", "RIGHT", "BOTTOM"))
    parser.add_argument("images", nargs="+")
    args = parser.parse_args()
    status = 0
    for path in args.images:
        try:
            with Image.open(path) as image:
                dents = outline(image, args.box)
            result = dict(path=path, result="dent" if dents else "no strong dent", dents=dents)
            status = max(status, int(bool(dents)))
        except (ValueError, OSError) as exc:
            result = dict(path=path, result="inconclusive", reason=str(exc))
            status = 2
        print(json.dumps(result))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
