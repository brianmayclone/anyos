#!/usr/bin/env python3
"""Pack the single-colour symbols into sysroot/System/media/ico.pak.

The symbols are Tabler Icons (MIT licence), taken unchanged from the package
`@tabler/icons` on npm. The pack holds their lines and areas, so that anyOS
draws them sharp at every size. Only needed for a new version of the set:

    tools/symbols.py FOLDER     the unpacked package, with `icons/` inside

`alpha(pack, name, filled, size)` draws one symbol for tools of the build.

Format, all numbers little-endian:

    "IPAK", version u16 = 3, filled u16, outline u16, grid u16 = 24,
    offset of the names u32, offset of the drawings u32
    per symbol, filled ones first, each group sorted by name:
        name offset u32, name length u16, 0 u16, drawing offset u32, length u32
    names, drawings

A drawing is a row of paths. Path: half the line width in 1/64 units (0 = fill
the area) u8, opacity u8, number of commands u16, one byte for each command
(0 move, 1 line, 2 cubic curve, 3 close), then all coordinates as i16 in
1/1024 units: two for a move or line, six for a curve.
"""
import math
from pathlib import Path
import re
import struct
import sys

PACK = Path(__file__).resolve().parents[1] / "sysroot/System/media/ico.pak"
MOVE, LINE, CURVE, CLOSE = range(4)
COUNT = {MOVE: 2, LINE: 2, CURVE: 6, CLOSE: 0}
TOKEN = re.compile(r"[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def arc(x0, y0, rx, ry, turn, large, sweep, x, y):
    """An elliptical arc as cubic curves (SVG 2, appendix B.2.4)."""
    if (x0, y0) == (x, y):
        return []
    rx, ry = abs(rx), abs(ry)
    if not rx or not ry:
        return [(LINE, (x, y))]
    c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
    dx, dy = (x0 - x) / 2, (y0 - y) / 2
    px, py = c * dx + s * dy, c * dy - s * dx
    grow = math.hypot(px / rx, py / ry)
    if grow > 1:
        rx, ry = rx * grow, ry * grow
    span = (rx * py) ** 2 + (ry * px) ** 2
    k = math.sqrt(max(0, (rx * ry) ** 2 / span - 1)) * (-1 if large == sweep else 1)
    mx, my = k * rx * py / ry, -k * ry * px / rx
    cx, cy = c * mx - s * my + (x0 + x) / 2, s * mx + c * my + (y0 + y) / 2
    a = math.atan2((py - my) / ry, (px - mx) / rx)
    b = math.atan2((-py - my) / ry, (-px - mx) / rx)
    if sweep and b < a:
        b += 2 * math.pi
    elif not sweep and b > a:
        b -= 2 * math.pi
    parts = max(1, math.ceil(abs(b - a) / (math.pi / 2) - 1e-6))
    step = (b - a) / parts
    k = 4 / 3 * math.tan(step / 4)
    place = lambda u, v: (cx + c * rx * u - s * ry * v, cy + s * rx * u + c * ry * v)
    out = []
    for i in range(parts):
        p, q = a + i * step, a + (i + 1) * step
        end = (x, y) if i == parts - 1 else place(math.cos(q), math.sin(q))
        out.append((CURVE, (*place(math.cos(p) - k * math.sin(p), math.sin(p) + k * math.cos(p)),
                            *place(math.cos(q) + k * math.sin(q), math.sin(q) - k * math.cos(q)), *end)))
    return out


def commands(text):
    """The commands of a `d` attribute, absolute and without shorthands."""
    tokens, at = TOKEN.findall(text), 0
    x = y = sx = sy = 0.0
    out, op, last, control = [], "", "", (0.0, 0.0)

    def number():
        nonlocal at
        at += 1
        return float(tokens[at - 1])

    def flag():
        # "a1 1 0 011 1": flags need no space behind them
        word = tokens[at]
        if len(word) > 1:
            tokens[at:at + 1] = [word[0], word[1:]]
        return number() != 0

    while at < len(tokens):
        if tokens[at].isalpha():
            op = tokens[at]
            at += 1
        kind, near = op.upper(), op.islower()
        ox, oy = (x, y) if near else (0.0, 0.0)
        if kind == "Z":
            out.append((CLOSE, ()))
            x, y = sx, sy
        elif kind == "M":
            x, y = ox + number(), oy + number()
            sx, sy = x, y
            out.append((MOVE, (x, y)))
            op = "l" if near else "L"
        elif kind in "LHV":
            x, y = (ox + number() if kind != "V" else x), (oy + number() if kind != "H" else y)
            out.append((LINE, (x, y)))
        elif kind in "CS":
            first = (ox + number(), oy + number()) if kind == "C" else \
                (2 * x - control[0], 2 * y - control[1]) if last in ("C", "S") else (x, y)
            control = (ox + number(), oy + number())
            x, y = ox + number(), oy + number()
            out.append((CURVE, (*first, *control, x, y)))
        elif kind in "QT":
            control = (ox + number(), oy + number()) if kind == "Q" else \
                (2 * x - control[0], 2 * y - control[1]) if last in ("Q", "T") else (x, y)
            ex, ey = ox + number(), oy + number()
            qx, qy = control
            out.append((CURVE, (x + (qx - x) * 2 / 3, y + (qy - y) * 2 / 3,
                                ex + (qx - ex) * 2 / 3, ey + (qy - ey) * 2 / 3, ex, ey)))
            x, y = ex, ey
        elif kind == "A":
            rx, ry, turn = number(), number(), number()
            large, sweep = flag(), flag()
            ex, ey = ox + number(), oy + number()
            out += arc(x, y, rx, ry, turn, large, sweep, ex, ey)
            x, y = ex, ey
        else:
            raise ValueError(f"unknown command {op!r}")
        last = kind
    return out


def drawing(svg):
    """The paths of one file: (half width, opacity, commands)."""
    root = dict(re.findall(r'([\w-]+)="([^"]*)"', re.search(r"<svg\b([^>]*)>", svg)[1]))
    group, shift = {}, (0, 0)
    out = []
    unknown = set(re.findall(r"<(\w+)", svg)) - {"svg", "g", "path"}
    if unknown:
        raise ValueError(f"unknown elements {unknown}")
    for closing, tag, words in re.findall(r"<(/?)(g|path)\b([^>]*)>", svg):
        own = dict(re.findall(r'([\w-]+)="([^"]*)"', words))
        move = re.fullmatch(r"translate\(([-\d.]+)[, ]+([-\d.]+)\)", own.get("transform", "translate(0 0)"))
        if not move or "fill-rule" in own or (tag == "path" and "transform" in own):
            raise ValueError("only a group can be moved, nothing else is supported")
        if tag == "g":
            group = {} if closing else own
            shift = (0, 0) if closing else (float(move[1]), float(move[2]))
            continue
        style = {**root, **group, **own}
        if style["d"].replace(" ", "") in ("M0h24v24H0z", "M00h24v24H0z"):
            continue
        opacity = round(float(style.get("opacity", 1)) * 255)
        path = [(op, tuple(n + shift[i % 2] for i, n in enumerate(v))) for op, v in commands(style["d"])]
        if style.get("fill", "black") != "none":
            out.append((0, opacity, path))
        if style.get("stroke", "none") != "none":
            out.append((round(float(style.get("stroke-width", 1)) * 32), opacity, path))
    return out


def encode(paths):
    out = b""
    for half, opacity, path in paths:
        numbers = [round(n * 1024) for _, values in path for n in values]
        out += struct.pack("<BBH", half, opacity, len(path)) + bytes(op for op, _ in path)
        out += struct.pack(f"<{len(numbers)}h", *numbers)
    return out


def pack(folder):
    groups = [sorted((f for f in (folder / "icons" / kind).glob("*.svg")), key=lambda f: f.stem.encode())
              for kind in ("filled", "outline")]
    if not all(groups):
        raise SystemExit(f"no symbols in {folder}/icons/filled and {folder}/icons/outline")
    index, names, drawings = b"", b"", b""
    for file in groups[0] + groups[1]:
        try:
            data = encode(drawing(file.read_text()))
        except (ValueError, IndexError, struct.error) as why:
            raise SystemExit(f"{file}: {why}")
        name = file.stem.encode()
        index += struct.pack("<IHHII", len(names), len(name), 0, len(drawings), len(data))
        names += name
        drawings += data
    start = 20 + len(index)
    head = struct.pack("<4sHHHHII", b"IPAK", 3, len(groups[0]), len(groups[1]), 24, start, start + len(names))
    return head + index + names + drawings


def symbols(data):
    """{(name, filled): paths} of a pack."""
    magic, version, filled, outline, _, names, drawings = struct.unpack_from("<4sHHHHII", data)
    if magic != b"IPAK" or version != 3:
        raise ValueError("not a pack of version 3")
    out = {}
    for i in range(filled + outline):
        start, length, _, at, size = struct.unpack_from("<IHHII", data, 20 + 16 * i)
        name = data[names + start:names + start + length].decode()
        out[name, i < filled] = data[drawings + at:drawings + at + size]
    return out


def lines(data):
    """The paths of a drawing as (half width, opacity, [[points]...])."""
    at = 0
    while at < len(data):
        half, opacity, count = struct.unpack_from("<BBH", data, at)
        ops = data[at + 4:at + 4 + count]
        at += 4 + count
        shapes = []
        for op in ops:
            n = COUNT[op]
            v = [k / 1024 for k in struct.unpack_from(f"<{n}h", data, at)]
            at += 2 * n
            if op == MOVE:
                shapes.append([tuple(v)])
            elif op == LINE:
                shapes[-1].append(tuple(v))
            elif op == CURVE:
                x, y = shapes[-1][-1]
                for i in range(1, 13):
                    t, u = i / 12, 1 - i / 12
                    a, b, c, d = u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t
                    shapes[-1].append((a * x + b * v[0] + c * v[2] + d * v[4], a * y + b * v[1] + c * v[3] + d * v[5]))
            else:
                first = shapes[-1][0]
                shapes[-1].append(first)
                shapes.append([first])
        yield half / 64, opacity / 255, shapes


def alpha(data, size):
    """One drawing as size x size bytes. Slow, for a few symbols in the build."""
    picture = [0.0] * (size * size)
    scale, fine = size / 24, 4
    for half, opacity, shapes in lines(data):
        cover = [0.0] * (size * size)
        parts = [(a[0] * scale, a[1] * scale, b[0] * scale, b[1] * scale)
                 for s in shapes for a, b in (zip(s, s[1:]) if len(s) > 1 else [])]
        if half:
            near, reach = [1e9] * (size * size), half * scale + 1
            for ax, ay, bx, by in parts:
                dx, dy = bx - ax, by - ay
                long = dx * dx + dy * dy
                for y in range(max(0, int(min(ay, by) - reach)), min(size, int(max(ay, by) + reach) + 1)):
                    for x in range(max(0, int(min(ax, bx) - reach)), min(size, int(max(ax, bx) + reach) + 1)):
                        px, py = x + .5 - ax, y + .5 - ay
                        t = min(1, max(0, (px * dx + py * dy) / long)) if long else 0
                        d = math.hypot(px - t * dx, py - t * dy)
                        near[y * size + x] = min(near[y * size + x], d)
            cover = [min(1, max(0, half * scale + .5 - d)) for d in near]
        else:
            parts += [(s[-1][0] * scale, s[-1][1] * scale, s[0][0] * scale, s[0][1] * scale) for s in shapes]
            for row in range(size * fine):
                y = (row + .5) / fine
                cuts = sorted((ax + (y - ay) * (bx - ax) / (by - ay), 1 if by > ay else -1)
                              for ax, ay, bx, by in parts if (ay <= y) != (by <= y))
                wind = 0
                for (x, way), (end, _) in zip(cuts, cuts[1:]):
                    wind += way
                    if wind:
                        for px in range(max(0, int(x)), min(size, int(end) + 1)):
                            cover[row // fine * size + px] += max(0, min(end, px + 1) - max(x, px)) / fine
        picture = [1 - (1 - p) * (1 - min(1, c) * opacity) for p, c in zip(picture, cover)]
    return bytes(round(p * 255) for p in picture)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    PACK.write_bytes(pack(Path(sys.argv[1])))
    print(f"wrote {PACK} ({PACK.stat().st_size:,} bytes)")
