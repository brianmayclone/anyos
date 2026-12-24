#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Write the two-size monochrome pointer that windows_cursor.c loads."""
import struct
import sys


def image(size):
    stride = (size + 31) // 32 * 4
    color = [bytearray(stride) for _ in range(size)]
    mask = [bytearray(b"\xff" * stride) for _ in range(size)]
    color[0][0] = 0xC0  # white, inverted
    mask[0][0] = 0x7F
    header = struct.pack("<IiiHHIIiiII", 40, size, 2 * size, 1, 1, 0, 0, 0, 0, 0, 0)
    return header + struct.pack("<II", 0, 0xFFFFFF) + b"".join(color[::-1] + mask[::-1])


images = [(48, 7, 11, image(48)), (32, 5, 9, image(32))]
out = struct.pack("<HHH", 0, 2, len(images))
at = 6 + 16 * len(images)
for size, x, y, data in images:
    out += struct.pack("<BBBBHHII", size, size, 2, 0, x, y, len(data), at)
    at += len(data)
out += b"".join(i[3] for i in images)
open(sys.argv[1], "wb").write(out)
if len(sys.argv) > 2:  # the same as arrays, and as an animated pointer
    def chunk(name, data):
        return name + struct.pack("<I", len(data)) + data + b"\0" * (len(data) & 1)

    frames = chunk(b"LIST", b"fram" + chunk(b"icon", out) * 2)
    animated = chunk(b"RIFF", b"ACON" + chunk(b"anih", bytes(36)) + frames)
    with open(sys.argv[2], "w") as f:
        for name, data in ("cursor_file", out), ("animated_file", animated):
            f.write(f"static const unsigned char {name}[] = {{{','.join(map(str, data))}}};\n")
