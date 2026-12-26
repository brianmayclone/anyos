#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Each 64-bit graphics library of WXE gets a range of addresses of its own."""
import pathlib
import re
import struct
import sys

sys.dont_write_bytecode = True
ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts/wxe-mesa"))
import place_dll

OLD = 0x3_2401_0000


def library(size=0x3000, flags=0x40, entries=((10, 0x10), (10, 0x18), (0, 0))):
    data = bytearray(0x600)
    struct.pack_into("<I", data, 60, 0x80)
    struct.pack_into("<4sHH12xH", data, 0x80, b"PE\0\0", 0x8664, 2, 240)
    header = 0x80 + 24
    struct.pack_into("<H", data, header, 0x20B)
    struct.pack_into("<Q", data, header + 24, OLD)
    struct.pack_into("<I", data, header + 56, size)
    struct.pack_into("<H", data, header + 70, flags)
    struct.pack_into("<II", data, header + 112 + 40, 0x2000, 8 + 2 * len(entries))
    for i, part in enumerate(((0x200, 0x1000, 0x200, 0x200), (0x200, 0x2000, 0x200, 0x400))):
        struct.pack_into("<IIII", data, header + 240 + 40 * i + 8, *part)
    struct.pack_into("<QQQ", data, 0x210, OLD + 0x1234, OLD, 77)
    struct.pack_into("<II", data, 0x400, 0x1000, 8 + 2 * len(entries))
    for i, (kind, at) in enumerate(entries):
        struct.pack_into("<H", data, 0x408 + 2 * i, kind << 12 | at)
    return bytes(data)


def refused(**changes):
    try:
        place_dll.place(library(**changes), place_dll.FIRST)
    except SystemExit:
        return True
    return False


new = place_dll.address("wxe_gallium_wgl.dll")
moved = place_dll.place(library(), new)
assert struct.unpack_from("<QQQ", moved, 0x210) == (new + 0x1234, new, 77)
assert struct.unpack_from("<Q", moved, 0x80 + 24 + 24)[0] == new
# Moving it back gives the same bytes, apart from the checksum.
back, field = bytearray(place_dll.place(moved, OLD)), 0x80 + 24 + 64
back[field:field + 4] = bytes(4)
assert bytes(back) == library()
assert refused(size=place_dll.RANGE + 1) and refused(flags=0) and refused(entries=((3, 0),))
assert refused(entries=((10, 0x1FC),))

places = [place_dll.address(name) for name in place_dll.LIBRARIES]
assert len(set(places)) == len(places) and all(p % place_dll.RANGE == 0 for p in places)
# The generated libraries lie below, relocated copies of others above.
generated = (ROOT / "libs/libwxecore/src/wxedll.rs").read_text()
first, step = re.search(r"0x([0-9A-F_]+)u64 \+ slot \* 0x([0-9A-F_]+)", generated).groups()
number = lambda text: int(text.replace("_", ""), 16)
assert number(first) + 0x1000 * number(step) <= place_dll.FIRST
area = re.search(r"const AREA: u64 = 0x([0-9a-f_]+)", (ROOT / "kernel/src/task/loader/windows/shared.rs").read_text())
assert max(places) + place_dll.RANGE <= number(area[1])
# Every 64-bit library in the image goes through it.
for name in ("opengl", "d3d11", "d3d12"):
    stage = (ROOT / f"scripts/wxe-mesa/stage-{name}.sh").read_text()
    assert "place_dll.py" in stage and not re.search(r"install .*share/wxe/.*\.dll", stage), name
print("addresses of the graphics libraries: ok")
