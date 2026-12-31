#!/usr/bin/env python3
# Copyright (c) 2024-2026 Christian Moeller
# SPDX-License-Identifier: MIT
"""Build the anyOS icon catalogue from the SVG sources in assets/icons.

  icons.py sync     write the shared palette gradients into the sources
  icons.py build    render every .ico and .png listed in catalog.json
  icons.py check    fail when a source or a generated file is out of date

NAME.svg is the full drawing. NAME.small.svg is a separate drawing on a 16 px
grid and is used below 32 px. Files in scenes are banners that place catalogue
drawings with <!-- icon NAME X Y SIZE -->. See docs/icons.md for the rules.
Rendering needs rsvg-convert and Pillow. The build itself only copies files.
"""
import io
import json
import re
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "assets" / "icons"
SIZES = (16, 20, 24, 32, 40, 48, 56, 64, 96, 128, 256)
SMALL = 32  # first size that uses the full drawing
LIMIT = 256 * 1024  # the icon loaders reject larger files
DEFS = re.compile(r"<defs>\n.*?</defs>\n", re.S)
PLACED = re.compile(r"<!-- icon (\S+) (\S+) (\S+) (\S+) -->\n")
SCENE_SCALE = 2  # stays sharp on displays with a scale factor
GRADIENT = re.compile(r'<(\w+Gradient) id="([\w-]+)".*?</\1>')


def palette():
    text = (SRC / "palette.svg").read_text()
    return {m[2]: m[0] for m in GRADIENT.finditer(text)}


def synced(text, colors):
    """Return the source with exactly the palette gradients it refers to."""
    body = DEFS.sub("", text)
    own = set(re.findall(r'<clipPath id="([\w-]+)"', body))
    used = sorted(set(re.findall(r"url\(#([\w-]+)\)", body)) - own)
    missing = [name for name in used if name not in colors]
    if missing:
        raise SystemExit(f"unknown palette entries: {missing}")
    if not used:
        return body
    defs = "<defs>\n" + "".join(colors[name] + "\n" for name in used) + "</defs>\n"
    head, rest = body.split(">\n", 1)
    return head + ">\n" + defs + rest


def sources():
    return sorted(p for p in SRC.rglob("*.svg") if p.name != "palette.svg")


def render(path, size):
    from PIL import Image

    png = subprocess.run(
        ["rsvg-convert", "-w", str(size), "-h", str(size), str(path)],
        check=True, stdout=subprocess.PIPE).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")


def drawing(name, size):
    small = SRC / f"{name}.small.svg"
    return small if size < SMALL and small.exists() else SRC / f"{name}.svg"


def ico(name):
    frames = []
    for size in SIZES:
        out = io.BytesIO()
        render(drawing(name, size), size).save(out, "PNG", optimize=True)
        frames.append((size, out.getvalue()))
    offset = 6 + 16 * len(frames)
    head = struct.pack("<HHH", 0, 1, len(frames))
    for size, data in frames:
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    return head + b"".join(data for _, data in frames)


def png(name, size):
    out = io.BytesIO()
    render(drawing(name, size), size).save(out, "PNG", optimize=True)
    return out.getvalue()


def scene(name, width=None):
    """Render a banner with the drawings it places, at SCENE_SCALE without a width."""
    from PIL import Image

    def place(m):
        body = DEFS.sub("", (SRC / f"{m[1]}.svg").read_text())
        body = body.split(">\n", 1)[1].rsplit("</svg>", 1)[0]
        return f'<g transform="translate({m[2]} {m[3]}) scale({float(m[4]) / 64})">\n{body}</g>\n'

    text = PLACED.sub(place, (SRC / f"{name}.svg").read_text())
    width = width or int(re.search(r'viewBox="0 0 (\d+)', text)[1]) * SCENE_SCALE
    data = subprocess.run(["rsvg-convert", "-w", str(width)], check=True,
                          input=synced(text, palette()).encode(), stdout=subprocess.PIPE).stdout
    out = io.BytesIO()
    Image.open(io.BytesIO(data)).convert("RGBA").save(out, "PNG", optimize=True)
    return out.getvalue()


def main():
    command = sys.argv[1] if len(sys.argv) > 1 else ""
    if command not in ("sync", "build", "check"):
        raise SystemExit(__doc__)
    colors, stale = palette(), []
    for path in sources():
        text = path.read_text()
        want = synced(text, colors)
        if want != text:
            stale.append(path)
            if command != "check":
                path.write_text(want)
    if command != "sync":
        for name, targets in json.loads((SRC / "catalog.json").read_text()).items():
            data = {}
            for target in targets:
                # A banner that is shown larger names its width: "file.png 1540"
                target, _, width = target.partition(" ")
                kind = target.rsplit(".", 1)[1] + width
                if kind not in data:
                    if name.startswith("scenes/"):
                        data[kind] = scene(name, int(width or 0))
                    else:
                        data[kind] = ico(name) if kind == "ico" else png(name, 64)
                if len(data[kind]) > LIMIT:
                    raise SystemExit(f"{target}: {len(data[kind])} bytes exceed {LIMIT}")
                path = ROOT / target
                if not path.exists() or path.read_bytes() != data[kind]:
                    stale.append(path)
                    if command == "build":
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(data[kind])
    for path in stale:
        print(("stale " if command == "check" else "wrote ") + str(path.relative_to(ROOT)))
    if command == "check" and stale:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
