# SPDX-License-Identifier: MIT
"""A disk that already has the programs of a run. Packing them takes minutes, so it is done once.
Beside it is a list with the sum of each file, and a run packs only what differs from that."""
import hashlib
import json
import os
import subprocess
from pathlib import Path


def total(path):
    """The sum of a file, or of all files of a folder with their names"""
    path = Path(path)
    if path.is_symlink():
        return "link " + os.readlink(path)
    if path.is_dir():
        inner = [(item.name, total(item)) for item in sorted(path.iterdir())]
        return "folder " + hashlib.sha256(json.dumps(inner).encode()).hexdigest()
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def listing(disk):
    return disk.with_suffix(".files.json")


def wanted(files):
    """The last one counts if several go to the same place."""
    return {place: source for source, place in files}


def missing(disk, files):
    """The files of a run that this disk does not have yet, in their order. All of them for
    a disk without a list."""
    if not listing(disk).exists():
        return files
    have = json.loads(listing(disk).read_text())
    last = wanted(files)
    more = []
    for source, place in files:
        if last[place] is not source or have.get(place) == total(source):
            continue
        if place in have and Path(source).is_dir():
            # What is gone from the folder would stay on the disk.
            raise SystemExit(f"{place} has changed, prepare the disk again")
        more.append((source, place))
    return more


def prepare(base, disk, files, inject):
    """`disk` becomes `base` with these files. It only appears when it is whole."""
    made, layer = disk.with_suffix(".new"), disk.with_suffix(".layer")
    listing(disk).unlink(missing_ok=True)
    for old in (disk, made, layer):
        old.unlink(missing_ok=True)
    try:
        subprocess.run(["cp", "--sparse=always", "--reflink=auto", base, made], check=True)
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", made.resolve(), layer], check=True)
        sums = {place: total(source) for place, source in wanted(files).items()}
        inject(made, layer, files)
        if sums != {place: total(source) for place, source in wanted(files).items()}:
            raise SystemExit("a file has changed meanwhile")
        subprocess.run(["qemu-img", "commit", "-q", layer], check=True)
        made.chmod(0o444)
        made.rename(disk)
        listing(disk).write_text(json.dumps(sums, indent=1) + "\n")
    finally:
        made.unlink(missing_ok=True)
        layer.unlink(missing_ok=True)
