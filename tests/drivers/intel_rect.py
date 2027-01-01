# SPDX-License-Identifier: MIT
"""Gen9 rectangle copies with linear and Y-tiled 32-bit surfaces.

Decode the observed unscaled texture-copy state, not general shaders.
Field positions follow the public Gen9 command and surface descriptions.
"""
import struct
from typing import NamedTuple


class Surface(NamedTuple):
    address: int
    width: int
    height: int
    pitch: int
    tiled: bool

    def span(self, x, y):
        """Address and contiguous bytes to the next Y tile column."""
        offset = x * 4
        if not self.tiled:
            return self.address + y * self.pitch + offset, self.pitch - offset
        # A 128 by 32 byte tile consists of eight 16-byte wide columns.
        tile = y // 32 * self.pitch * 32 + offset // 128 * 4096
        column = offset % 128 // 16 * 512
        return self.address + tile + column + y % 32 * 16 + offset % 16, 16 - offset % 16


def copy(engine, context, words):
    if (len(words) != 7 or words[1] != 15 or words[2] % 3 or not 0 < words[2] <= 384
            or words[4:] != [1, 0, 0] or not all(hasattr(context, k) for k in ('binding', 'surface', 'vertex'))):
        return False

    def uint(address):
        return struct.unpack('<I', engine.view(context, address, 4, False))[0]

    base = context.surface
    surfaces = []
    for index in range(2):
        at = base + uint(base + context.binding + index * 4)
        control, size = uint(at), uint(at + 8)
        pitch = (uint(at + 12) & 0x3ffff) + 1
        width, height = (size & 0x3fff) + 1, (size >> 16 & 0x3fff) + 1
        mode = control >> 12 & 3
        if (control >> 29 != 1 or control >> 18 & 1023 != 0xc0 or mode not in (0, 3)
                or pitch < width * 4 or mode and pitch % 128):
            return False
        address = uint(at + 32) | uint(at + 36) << 32
        if pitch % 4 or address % (4096 if mode else 4):
            return False
        surfaces.append(Surface(address, width, height, pitch, bool(mode)))
    # Texture at binding zero, render target at binding one.
    src, dst = surfaces
    v, stride = context.vertex
    if stride != 24:
        return False
    # No invalidate can occur inside one draw. Keep the two current pages
    # here, otherwise alternating source and destination evicts each read.
    pages = [None, None]

    def span(index, address, count):
        page, offset = divmod(address, 4096)
        if pages[index] is None or pages[index][0] != page:
            pages[index] = (page, engine.view(context, page * 4096, 4096, False))
        return pages[index][1][offset:offset + count]

    for start in range(words[3], words[3] + words[2], 3):
        points = []
        for n in range(start, start + 3):
            values = [uint(v + n * stride + 4*i) for i in range(4)]
            x, y, u, t = struct.unpack('<4f', struct.pack('<4I', *values))
            if not (0 <= x <= dst.width and 0 <= y <= dst.height and 0 <= u <= 1 and 0 <= t <= 1):
                return False
            points.append((round(x), round(y), round(u * src.width), round(t * src.height)))
        x0, y0, sx, sy = map(min, zip(*points))
        x1, y1, right, bottom = map(max, zip(*points))
        corners = {(x, y) for x, y, _, _ in points}
        if len(corners) != 3 or not corners <= {(x, y) for x in (x0, x1) for y in (y0, y1)}:
            return False
        if (right - sx != x1 - x0 or bottom - sy != y1 - y0 or
                any(x - x0 != u - sx or y - y0 != t - sy for x, y, u, t in points)):
            return False
        for y in range(y0, y1):
            x = x0
            while x < x1:
                a, m = src.span(sx + x - x0, sy + y - y0)
                b, n = dst.span(x, y)
                part = min(m, n, 4096 - a % 4096, 4096 - b % 4096, 4 * (x1 - x))
                span(0, b, part)[:] = span(1, a, part)
                x += part // 4
    return True
