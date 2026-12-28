#!/usr/bin/env python3
"""blake2b.py PROGRAM: compares libs/liba64/src/blake2b.h with the one of Python."""
import hashlib
import subprocess
import sys

for key in (b"", bytes(range(32)), b"\xff" * 32):
    for size in (0, 1, 63, 127, 128, 129, 255, 256, 257, 1000, 4096):
        want = hashlib.blake2b(bytes(i & 255 for i in range(size)), digest_size=32, key=key).hexdigest()
        got = subprocess.run([sys.argv[1], key.hex(), str(size)], check=True, capture_output=True, text=True).stdout.split()
        assert got == [want] * 4, (key, size)
print("blake2b ok")
