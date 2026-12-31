#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Writes a small MSI database without other tools.

A table is a name, its columns and its rows. Columns are "Name:s72", "Name:i2"
or "Name:v0" for a stream. A star marks a key, a question mark an empty value.
"""
import struct

DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._"
FREE, END, FAT = 0xFFFFFFFF, 0xFFFFFFFE, 0xFFFFFFFD


def stream_name(text, table=False):
    out, at = [0x4840] if table else [], 0
    while at < len(text):
        first = DIGITS.find(text[at])
        second = DIGITS.find(text[at + 1]) if at + 1 < len(text) else -1
        if first >= 0 and second >= 0:
            out.append(0x3800 + first + (second << 6))
            at += 2
        else:
            out.append(0x4800 + first if first >= 0 else ord(text[at]))
            at += 1
    return struct.pack(f"<{len(out)}H", *out)


def compound(streams):
    """An OLE compound file with its streams in the root directory."""
    sectors, fat = [], []

    def store(data):
        if not data:
            return END
        first, count = len(sectors), (len(data) + 511) // 512
        sectors.extend(data[i * 512:(i + 1) * 512].ljust(512, b"\0") for i in range(count))
        fat.extend([*range(first + 1, first + count), END])
        return first

    mini, mini_fat, entries = b"", [], []
    # The directory is a tree ordered by length and name, here without left sides.
    for name, data in sorted(streams, key=lambda s: (len(s[0]), struct.unpack(f"<{len(s[0]) // 2}H", s[0]))):
        if len(data) >= 4096:
            entries.append((name, 2, store(data), len(data)))
            continue
        first, count = len(mini_fat), (len(data) + 63) // 64
        mini += data.ljust(count * 64, b"\0")
        mini_fat.extend([*range(first + 1, first + count), END] if count else [])
        entries.append((name, 2, first if count else END, len(data)))
    entries.insert(0, ("Root Entry".encode("utf-16-le"), 5, store(mini), len(mini)))
    directory = b""
    for i, (name, kind, first, size) in enumerate(entries):
        right = i + 1 if 0 < i < len(entries) - 1 else FREE
        child = 1 if not i and len(entries) > 1 else FREE
        guid = bytes.fromhex("84100c0000000000c000000000000046") if not i else bytes(16)
        directory += (name.ljust(64, b"\0") + struct.pack("<HBBIII", len(name) + 2, kind, 1, FREE, right, child)
                      + guid + bytes(20) + struct.pack("<IQ", first, size))
    directory_at = store(directory)
    mini_at = store(struct.pack(f"<{len(mini_fat)}I", *mini_fat).ljust((len(mini_fat) + 127) // 128 * 512, b"\xff"))
    blocks = 1
    while (len(sectors) + blocks + 127) // 128 > blocks:
        blocks += 1
    assert blocks <= 109
    fat_at = len(sectors)
    fat += [FAT] * blocks
    table = struct.pack(f"<{len(fat)}I", *fat).ljust(blocks * 512, b"\xff")
    header = bytes.fromhex("d0cf11e0a1b11ae1") + bytes(16) + struct.pack("<5H", 0x3E, 3, 0xFFFE, 9, 6) + bytes(6)
    header += struct.pack("<9I", 0, blocks, directory_at, 0, 4096, mini_at, (len(mini_fat) + 127) // 128, END, 0)
    header += struct.pack("<109I", *(fat_at + i if i < blocks else FREE for i in range(109)))
    return header + b"".join(sectors) + table


def database(tables, streams=()):
    """`tables` is a list of (name, columns, rows), `streams` of (name, bytes)."""
    strings, uses = {"": 0}, [0]

    def text(value):
        if value and value not in strings:
            strings[value] = len(strings)
            uses.append(0)
        uses[strings[value]] += bool(value)
        return strings[value]

    out, columns = [], []
    for name, fields, rows in tables:
        cells = []
        for number, field in enumerate(fields):
            label, kind = field.rstrip("*?").split(":")
            size = int(kind[1:])
            flags = {"s": 0x0D00, "i": 0x0500 if size == 2 else 0x0100, "v": 0x0900}[kind[0]]
            flags |= size | (0x2000 if "*" in field else 0) | (0x1000 if "?" in field else 0)
            columns.append((name, number + 1, label, flags))
            for row in rows:
                value = row[number]
                if kind[0] == "s":
                    cells.append(struct.pack("<H", text(value)))
                elif kind[0] == "v":
                    cells.append(struct.pack("<H", 1))
                else:
                    form, bias = ("<H", 0x8000) if size == 2 else ("<I", 1 << 31)
                    cells.append(struct.pack(form, 0 if value is None else value + bias))
        out.append((stream_name(name, True), b"".join(cells)))
    names = [struct.pack("<H", text(name)) for name, _, _ in tables]
    out.append((stream_name("_Tables", True), b"".join(names)))
    cells = [[text(c[0]) for c in columns], [c[1] + 0x8000 for c in columns],
             [text(c[2]) for c in columns], [c[3] ^ 0x8000 for c in columns]]
    out.append((stream_name("_Columns", True), b"".join(struct.pack(f"<{len(c)}H", *c) for c in cells)))
    values = [value.encode("cp1252") for value in strings][1:]
    pool = struct.pack("<HH", 1252, 0) + b"".join(struct.pack("<HH", len(v), n) for v, n in zip(values, uses[1:]))
    out += [(stream_name("_StringPool", True), pool), (stream_name("_StringData", True), b"".join(values))]
    out += [(stream_name(name), data) for name, data in streams]
    out.append(("\x05SummaryInformation".encode("utf-16-le"), summary()))
    return compound(out)


def summary():
    """Platform, package code, version of the installer and kind of the source"""
    def text(value):
        data = value.encode() + b"\0"
        return struct.pack("<II", 30, len(data)) + data.ljust((len(data) + 3) // 4 * 4, b"\0")

    values = [(1, struct.pack("<Ihh", 2, 1252, 0)), (7, text("Intel;1033")),
              (9, text("{0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0}")), (14, struct.pack("<II", 3, 200)),
              (15, struct.pack("<II", 3, 2))]
    index, body = b"", b""
    for key, value in values:
        index += struct.pack("<II", key, 8 + 8 * len(values) + len(body))
        body += value
    section = struct.pack("<II", 8 + len(index) + len(body), len(values)) + index + body
    format_id = bytes.fromhex("e0859ff2f94f6810ab9108002b27b3d9")
    return struct.pack("<HHI", 0xFFFE, 0, 0x20005) + bytes(16) + struct.pack("<I", 1) + format_id + struct.pack("<I", 48) + section
