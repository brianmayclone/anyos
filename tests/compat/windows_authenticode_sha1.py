#!/usr/bin/env python3
"""Check WXE's signature code on files signed with SHA-1, up to 2015.

Pass files that Microsoft signed in that time: installer databases, cabinets or
programs, for example the packages inside the Visual C++ 2012 redistributable.
Each has to be accepted, and refused after a change and by the strict check.
"""
import ctypes as c
from datetime import datetime, timezone
from pathlib import Path
import sys
import tempfile

from windows_authenticode import BAD_DIGEST, READ, Store, build


def status(auth, data, legacy=1):
    place = 0

    @READ
    def read(_, target, count):
        nonlocal place
        if count > len(data) - place:
            return 0
        c.memmove(target, data[place:place + count], count)
        place += count
        return 1

    now = datetime.now(timezone.utc)
    store = Store(date=int(now.strftime("%Y%m%d")), clock=int(now.strftime("%H%M%S")), legacy=legacy)
    return auth(None, read, len(data), c.byref(store))


with tempfile.TemporaryDirectory() as folder:
    auth = build(folder)
    for path in map(Path, sys.argv[1:]):
        data = path.read_bytes()
        changed = bytearray(data)
        changed[len(data) // 2] ^= 1
        result = status(auth, data), status(auth, bytes(changed)), status(auth, data, 0)
        print(path.name, *map(hex, result))
        if result[0] or result[1] != BAD_DIGEST or not result[2]:
            raise SystemExit(f"{path.name}: wrong result")
