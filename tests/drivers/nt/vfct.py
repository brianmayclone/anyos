#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""The ACPI table VFCT, where the firmware keeps the BIOS of AMD's built-in graphics.

    python3 -I tests/drivers/nt/vfct.py TABLE        # what is in it

A virtual machine needs a copy of the table of its host, which only root may read.
The entry names the place of the card, and that is another one in the guest. Only the
place and the checksum change, the BIOS stays as it is. Layout as in atombios.h of Linux.
"""
import struct
import sys

HEAD, FIRST, ENTRY = 36, 52, struct.Struct("<IIIHHHHII")


def entries(table):
    """[(offset, bus, device, function, vendor, device id, bytes of the BIOS)]"""
    if table[:4] != b"VFCT" or len(table) < FIRST + 8 or struct.unpack_from("<I", table, 4)[0] != len(table):
        raise ValueError("no complete VFCT table")
    at, found = struct.unpack_from("<I", table, FIRST)[0], []
    while at and at + ENTRY.size <= len(table):
        bus, device, function, vendor, number, _, _, _, size = ENTRY.unpack_from(table, at)
        if not size or at + ENTRY.size + size > len(table):
            break
        found.append((at, bus, device, function, vendor, number, size))
        at += ENTRY.size + size
    return found


def moved(table, ids, place):
    """The table with the card `ids` (vendor, device) at `place` (bus, device, function)"""
    mine = [e for e in entries(table) if e[4:6] == tuple(ids)]
    if len(mine) != 1:
        raise ValueError(f"{len(mine)} entries for this card")
    new = bytearray(table)
    struct.pack_into("<III", new, mine[0][0], *place)
    new[9] = 0
    new[9] = -sum(new) & 0xFF
    return bytes(new)


if __name__ == "__main__":
    for at, bus, device, function, vendor, number, size in entries(open(sys.argv[1], "rb").read()):
        print(f"{bus:02x}:{device:02x}.{function} {vendor:04x}:{number:04x}, {size} bytes of BIOS at {at:#x}")
