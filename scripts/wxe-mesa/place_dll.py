#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""place_dll.py SOURCE TARGET: install a 64-bit library at an address of its own.

WXE maps a library of its System32 at the address that the file names, so that
all programs share one copy. The compiler derives this address from the file
name, and two of the graphics libraries overlapped: the second one was read
again as a private copy for every program. Each library now has a range of
its own, far above those that libs/libwxecore/src/wxedll.rs gives to the
generated ones."""
import pathlib
import struct
import sys

FIRST = 0x2000_0000_0000
RANGE = 0x1000_0000
# Keep the order. Add new libraries at the end.
LIBRARIES = ["d3d11.dll", "vulkan.dll", "d3d12.dll", "d3d12core.dll", "opengl32.dll", "wxe_gallium_wgl.dll",
             "d3dcompiler_47.dll", "vulkan_card.dll", "vulkan_loader.dll"]
DYNAMIC_BASE = 0x40
DIR64 = 10


def address(name: str) -> int:
    if name not in LIBRARIES:
        raise SystemExit(f"{name} has no address, add it to {__file__}")
    return FIRST + LIBRARIES.index(name) * RANGE


def place(image: bytes, base: int) -> bytes:
    data = bytearray(image)
    pe = struct.unpack_from("<I", data, 60)[0]
    machine, count = struct.unpack_from("<HH", data, pe + 4)
    optional, table = pe + 24, pe + 24 + struct.unpack_from("<H", data, pe + 20)[0]
    if data[pe:pe + 4] != b"PE\0\0" or machine != 0x8664 or struct.unpack_from("<H", data, optional)[0] != 0x20B:
        raise SystemExit("not a 64-bit library")
    old, size = struct.unpack_from("<Q", data, optional + 24)[0], struct.unpack_from("<I", data, optional + 56)[0]
    flags = struct.unpack_from("<H", data, optional + 70)[0]
    start, length = struct.unpack_from("<II", data, optional + 112 + 5 * 8)
    if size > RANGE or not flags & DYNAMIC_BASE or not length:
        raise SystemExit("the library is too large or cannot be moved")
    sections = [struct.unpack_from("<IIII", data, table + 40 * i + 8) for i in range(count)]

    def place_of(rva: int, size: int) -> int:
        for _, first, raw, offset in sections:
            if first <= rva and rva + size <= first + raw:
                return rva - first + offset
        raise SystemExit(f"nothing stored at {rva:#x}")

    block, end = place_of(start, length), place_of(start, length) + length
    while block + 8 <= end:
        page, size = struct.unpack_from("<II", data, block)
        if size < 8 or block + size > end:
            raise SystemExit("damaged relocations")
        for entry in struct.unpack_from(f"<{(size - 8) // 2}H", data, block + 8):
            if entry >> 12 == DIR64:
                at = place_of(page + (entry & 0xFFF), 8)
                pointer = struct.unpack_from("<Q", data, at)[0]
                struct.pack_into("<Q", data, at, (pointer - old + base) & (1 << 64) - 1)
            elif entry >> 12:
                raise SystemExit(f"unknown relocation {entry >> 12}")
        block += size
    struct.pack_into("<Q", data, optional + 24, base)
    struct.pack_into("<I", data, optional + 64, checksum(data, optional + 64))
    return bytes(data)


def checksum(data: bytes, field: int) -> int:
    padded = bytes(data[:field]) + bytes(4) + bytes(data[field + 4:]) + bytes(-len(data) % 2)
    total = sum(struct.unpack(f"<{len(padded) // 2}H", padded))
    while total >> 16:
        total = (total & 0xFFFF) + (total >> 16)
    return total + len(data)


def main() -> None:
    source, target = map(pathlib.Path, sys.argv[1:])
    placed = place(source.read_bytes(), address(target.name))
    target.parent.mkdir(parents=True, exist_ok=True)
    # Another program may have the old file open.
    part = target.with_name(target.name + ".part")
    part.write_bytes(placed)
    part.chmod(0o644)
    part.replace(target)


if __name__ == "__main__":
    main()
