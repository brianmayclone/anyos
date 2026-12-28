#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Count missing Intel manifest entries in DLLs also built for ARM64."""
import argparse
from collections import Counter
from pathlib import Path
import re


def compare(folder, tests):
    # The builder already resolves API contracts before writing missing.txt.
    # Count DLL/name pairs, including a name exposed by two public libraries.
    missing = set()
    for entry in (folder / "missing.txt").read_text().splitlines():
        dll, name = entry.split("!", 1)
        if dll.startswith("api-") or dll in ("kernelbase.dll", "wxegdi.dll"):
            continue
        if not name.startswith("Wxe") and (folder / dll).is_file():
            missing.add((dll, name))
    uses = Counter()
    for source in tests.glob("windows_*.c"):
        uses.update(set(re.findall(r"\b(\w+)\s*\(", source.read_text())))
    return sorted((uses[name], dll, name) for dll, name in missing)[::-1]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="fresh build-wxe-user.py output with missing.txt")
    parser.add_argument("--list", action="store_true", help="rank entries by number of C test files mentioning the name")
    args = parser.parse_args()
    rows = compare(args.folder, Path(__file__).resolve().parents[1])
    print(f"{len(rows)} missing DLL/name pairs in shared libraries")
    if args.list:
        print("test_files\tdll\tname")
        for count, dll, name in rows:
            print(count, dll, name, sep="\t")
