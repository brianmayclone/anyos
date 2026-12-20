#!/usr/bin/env python3
"""Build resources/oui.bin from the IEEE MA-L registry (oui.csv).

Usage: gen_oui.py /usr/share/ieee-data/oui.csv resources/oui.bin

Format (little endian):
  magic "OUI1", entry_count:u32, name_count:u32
  entries:  entry_count * [oui:3 bytes big-endian, name_index:u16]  (sorted)
  offsets:  name_count * u32 (into the string blob)
  blob:     names, each [len:u8, bytes...]
"""
import csv
import re
import struct
import sys

SUFFIXES = re.compile(
    r"[ ,]+(co\.?,? ?ltd\.?|corporation|corp\.?|incorporated|inc\.?|limited|ltd\.?|"
    r"gmbh( & co\.? kg)?|ag|s\.?a\.?|s\.?p\.?a\.?|b\.?v\.?|llc|l\.l\.c\.|plc|"
    r"technologies|technology|electronics|co\.?|company|oy|ab|as|a/s|kg|pte|pty)\.?$",
    re.I,
)


def short(name: str) -> str:
    name = " ".join(name.replace("\u00a0", " ").split())
    for _ in range(4):
        new = SUFFIXES.sub("", name).strip(" ,.")
        if new == name or len(new) < 3:
            break
        name = new
    return name.encode("utf-8")[:40].decode("utf-8", "ignore")


def main(src: str, dst: str) -> None:
    entries = {}
    with open(src, newline="", encoding="utf-8", errors="replace") as f:
        for row in csv.DictReader(f):
            if row.get("Registry") != "MA-L":
                continue
            oui = int(row["Assignment"], 16)
            entries[oui] = short(row["Organization Name"])
    names = sorted(set(entries.values()))
    index = {n: i for i, n in enumerate(names)}
    out = bytearray(b"OUI1")
    out += struct.pack("<II", len(entries), len(names))
    for oui in sorted(entries):
        out += oui.to_bytes(3, "big") + struct.pack("<H", index[entries[oui]])
    blob = bytearray()
    offsets = []
    for n in names:
        b = n.encode("utf-8")[:255]
        offsets.append(len(blob))
        blob += bytes([len(b)]) + b
    for o in offsets:
        out += struct.pack("<I", o)
    out += blob
    with open(dst, "wb") as f:
        f.write(out)
    print(f"{len(entries)} OUIs, {len(names)} vendors, {len(out)} bytes")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
