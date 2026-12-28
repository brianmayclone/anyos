#!/usr/bin/env python3
"""The sources that the GPL and LGPL ask for, packed for download beside the
finished Android, exactly as they were compiled.

android_sources.py FOLDER    makes FOLDER/android-sources-….tar.xz

Needs ANYOS_ANDROID_SOURCE and ANYOS_ANDROID_OUTPUT, see build_android.py.
"""
import os
from pathlib import Path
import sys
import tarfile

import android_licenses
import build_android as android


def add(archive, folder, name):
    def plain(entry):
        if Path(entry.name).name == ".git":
            return None
        entry.uid = entry.gid = entry.mtime = 0
        entry.uname = entry.gname = ""
        return entry
    archive.add(folder, name, filter=plain)


def main():
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_dir():
        sys.exit(__doc__)
    source, output = (Path(os.environ[f"ANYOS_ANDROID_{part}"]).resolve() for part in ("SOURCE", "OUTPUT"))
    offer = android_licenses.to_offer(android_licenses.parts(output), android.projects())
    target = Path(sys.argv[1]) / f"{android.sources_name()}.tar.xz"
    with tarfile.open(target, "x:xz") as archive:
        add(archive, android.RECIPE, "scripts/android")
        for path in offer:
            print(path, flush=True)
            add(archive, source / path, path)
    print(target)


if __name__ == "__main__":
    main()
