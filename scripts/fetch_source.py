#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Put the sources that several parts of the build need into a folder.

fetch_source.py FOLDER mesa|llvm...
They are downloaded once into the shared cache, with a second server for Mesa,
and checked. The scripts in wxe-mesa/ use a file that is already in its place.
"""
import os
from pathlib import Path
import shutil
import sys

from build_axe import acquire
from build_axe_lavapipe import LLVM, MESA


def main():
    folder = Path(sys.argv[1])
    cache = Path(os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    folder.mkdir(parents=True, exist_ok=True)
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    for name in sys.argv[2:]:
        spec = {"mesa": MESA, "llvm": LLVM}[name]
        target = folder / spec[0]
        if target.exists():
            continue
        source = acquire(cache, spec)
        part = folder / f"{spec[0]}.{os.getpid()}"
        try:
            os.link(source, part)
        except OSError:
            shutil.copyfile(source, part)
        part.replace(target)


if __name__ == "__main__":
    main()
