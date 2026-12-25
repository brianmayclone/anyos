#!/usr/bin/env python3
"""library.py BITCODE OUTPUT: a .metallib for the test of Metal. All functions share one piece of bitcode."""
import struct
import sys

FUNCTIONS = {"corner_from_buffer": 0, "corner_from_attributes": 0, "plain": 1, "pictured": 1, "group_sum": 2}
code = open(sys.argv[1], "rb").read()


def tag(name, data):
    return name + struct.pack("<H", len(data)) + data


entries = b""
for name, kind in FUNCTIONS.items():
    body = tag(b"NAME", name.encode() + b"\0") + tag(b"TYPE", bytes([kind])) + tag(b"MDSZ", struct.pack("<Q", len(code))) + tag(b"OFFT", bytes(24)) + b"ENDT"
    entries += struct.pack("<I", len(body) + 4) + body
listing = struct.pack("<I", len(FUNCTIONS)) + entries
start = 88 + len(listing)
head = b"MTLB" + bytes(12) + struct.pack("<Q", start + len(code)) + struct.pack("<8Q", 88, len(listing), start, 0, start, 0, start, len(code))
open(sys.argv[2], "wb").write(head + listing + code)
