#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare two small 8-bit ClassicWorld saves from offline WXE runs (#1406)."""
import argparse
from collections import Counter
import gzip
from pathlib import Path
import sys
import zlib


class Tags:
    """Walk big-endian NBT without constructing a tree of block or metadata objects."""

    def __init__(self, data):
        self.data = memoryview(data)
        self.pos = 0

    def take(self, size):
        start = self.pos
        if size < 0 or start + size > len(self.data):
            raise ValueError("invalid length or truncated NBT")
        self.pos += size
        return self.data[start:self.pos]

    def number(self, size):
        return int.from_bytes(self.take(size), 'big', signed=size == 4)

    def string(self):
        return bytes(self.take(self.number(2)))

    def fields(self, depth):
        while kind := self.number(1):
            name = self.string()
            start = self.pos
            self.skip(kind, depth)
            yield name, (kind, self.data[start:self.pos])

    def skip(self, kind, depth):
        if depth > 64:
            raise ValueError("NBT nesting exceeds probe limit")
        if 1 <= kind <= 6:
            self.take((1, 2, 4, 8, 4, 8)[kind - 1])
        elif kind in (7, 11, 12):
            self.take(self.number(4) * {7: 1, 11: 4, 12: 8}[kind])
        elif kind == 8:
            self.take(self.number(2))
        elif kind == 9:
            child, count = self.number(1), self.number(4)
            if count < 0 or child > 12 or (not child and count):
                raise ValueError("invalid NBT list")
            for _ in range(count):
                self.skip(child, depth + 1)
        elif kind == 10:
            for _ in self.fields(depth + 1):
                pass
        else:
            raise ValueError(f"unknown NBT tag {kind}")


def load(path):
    limit = 64 * 1024 * 1024
    with gzip.open(path, 'rb') as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError("save exceeds 64 MiB uncompressed probe limit")
    tags = Tags(data)
    if tags.number(1) != 10 or tags.string() != b'ClassicWorld':
        raise ValueError("expected ClassicWorld root")
    fields = {}
    for key, value in tags.fields(1):
        if key in fields:
            raise ValueError(f"duplicate root field {key!r}")
        fields[key] = value
    if tags.pos != len(data):
        raise ValueError("trailing data after root")
    for key in (b'X', b'Y', b'Z'):
        if fields.get(key, (None,))[0] != 2:
            raise ValueError(f"expected short dimension {key!r}")
    dims = tuple(int.from_bytes(fields[k][1], 'big', signed=True) for k in (b'X', b'Y', b'Z'))
    kind, array = fields.pop(b'BlockArray', (None, None))
    if kind != 7 or any(key.startswith(b'BlockArray') for key in fields):
        raise ValueError("expected one 8-bit BlockArray")
    width, height, length = dims
    if min(dims) <= 0 or len(array) - 4 != width * height * length:
        raise ValueError("dimensions do not match block count")
    return dims, array[4:], fields


def compare(first, second):
    dims, blocks, fields = load(first)
    other, saved, metadata = load(second)
    if dims != other:
        raise ValueError("different world dimensions")
    changed = sorted(k for k in fields.keys() | metadata.keys() if fields.get(k) != metadata.get(k))
    print("Other changed root fields", changed)
    width, height, length = dims
    changes = Counter()
    for i, (old, new) in enumerate(zip(blocks, saved)):
        if old == new:
            continue
        y, offset = divmod(i, width * length)
        z, x = divmod(offset, width)
        # A fluid can spread horizontally or down from the layer above.
        neighbors = (i - 1 if x else None, i + 1 if x + 1 < width else None,
                     i - width if z else None, i + width if z + 1 < length else None,
                     i + width * length if y + 1 < height else None)
        opposite = {8: (10, 11), 9: (10, 11), 10: (8, 9), 11: (8, 9)}.get(old, ())
        contact = any(j is not None and blocks[j] in opposite for j in neighbors)
        changes[old, new, contact] += 1
    print(f"{width} x {height} x {length}, {sum(changes.values())} of {len(blocks)} blocks changed")
    for (old, new, contact), count in sorted(changes.items()):
        print(f"{old} -> {new}, opposite fluid beside or above in original={contact}, count={count}")
    return int(bool(changes or changed))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('first', type=Path)
    parser.add_argument('second', type=Path)
    args = parser.parse_args(argv)
    try:
        return compare(args.first, args.second)
    except (ValueError, OSError, EOFError, zlib.error) as error:
        print(f"Cannot compare saves: {error}", file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
