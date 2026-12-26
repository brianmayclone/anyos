#!/usr/bin/env python3
"""Turn the translations into sorted catalogues in which programs only look up.

build_translations.py FOLDER_WITH_JSON OUTPUT_FOLDER

Programs would otherwise read and take apart the whole JSON file at every
start. The layout is described in libs/stdlib/src/catalog.rs, which reads it.
"""
import json
from pathlib import Path
import struct
import sys

MAGIC = b"ANYTR001"
# What has no Swiss German wording yet appears in German.
FALLBACK = {"gsw": "de"}


def texts(path):
    found = json.loads(path.read_text(encoding="utf-8"))
    return {key.encode(): text.encode() for key, text in found.items() if isinstance(text, str)}


def catalogue(own, fallback=None):
    """The sizes of the sources tell a program that a JSON file was changed later."""
    entries = {**(texts(fallback) if fallback else {}), **texts(own)}
    table, strings = bytearray(), bytearray()
    start = 24 + 16 * len(entries)
    for key in sorted(entries):
        for text in key, entries[key]:
            table += struct.pack("<II", start + len(strings), len(text))
            strings += text
    sizes = own.stat().st_size, fallback.stat().st_size if fallback else 0
    return MAGIC + struct.pack("<IIII", len(entries), *sizes, 0) + table + strings


def main(source, output):
    output.mkdir(parents=True, exist_ok=True)
    for path in sorted(source.glob("*.json")):
        other = FALLBACK.get(path.stem)
        (output / f"{path.stem}.cat").write_bytes(catalogue(path, source / f"{other}.json" if other else None))


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
