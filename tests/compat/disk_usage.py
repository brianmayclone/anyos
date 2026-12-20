#!/usr/bin/env python3
"""Read-only inventory of guest disk allocations by top-level test directory."""
import argparse
import os
from pathlib import Path
import stat
import sys

SUFFIXES = {".qcow2", ".raw", ".img", ".vhd", ".vmdk", ".vdi", ".iso"}


def inventory(root):
    root = root.resolve(strict=True)
    device = root.stat().st_dev
    totals, seen, errors = {}, set(), []
    for directory, dirs, names in os.walk(root, onerror=errors.append):
        parent = Path(directory)
        # Charge hard links to the first directory in a stable traversal.
        dirs.sort()
        for name in dirs.copy():
            try:
                entry = (parent / name).lstat()
                if not stat.S_ISDIR(entry.st_mode) or entry.st_dev != device:
                    dirs.remove(name)
            except OSError as error:
                dirs.remove(name)
                errors.append(error)
        for name in names:
            path = parent / name
            if path.suffix.lower() not in SUFFIXES:
                continue
            try:
                entry = path.lstat()
            except OSError as error:
                errors.append(error)
                continue
            key = entry.st_dev, entry.st_ino
            if entry.st_dev != device or not stat.S_ISREG(entry.st_mode) or key in seen:
                continue
            seen.add(key)
            suite = "." if parent == root else parent.relative_to(root).parts[0]
            count, size = totals.get(suite, (0, 0))
            totals[suite] = count + 1, size + entry.st_blocks * 512
    return totals, errors


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", nargs="?", type=Path, default=Path(__file__).resolve().parents[2] / "build")
    totals, errors = inventory(parser.parse_args().root)
    print("Allocated GiB    Files  Directory")
    for suite, (count, size) in sorted(totals.items(), key=lambda row: -row[1][1]):
        print(f"{size / 2**30:13.2f} {count:8}  {suite}")
    if errors:
        print(f"Partial scan. {len(errors)} entries could not be inspected.", file=sys.stderr)
        sys.exit(1)
