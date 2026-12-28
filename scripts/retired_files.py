#!/usr/bin/env python3
"""List the files of earlier releases that the system no longer has.

retired_files.py NEW OLD... [--without FOLDER]: NEW and OLD are the manifests
(anyos-x86_64.manifest) of the coming and of all published releases. Writes
sysroot/System/retired-files. After an update, the system removes what is in
this list and still has the same content (bin/sysupdate/src/retired.rs).

Run it before a release that drops files. scripts/pack_update.py stops if a
file of the list is in the system again.
"""
import argparse
from pathlib import Path

LIST = Path(__file__).parents[1] / "sysroot/System/retired-files"


def records(manifest):
    head, *lines = manifest.read_text("ascii").splitlines()
    if not head.startswith("ANYOS-1\t"):
        raise SystemExit(f"{manifest} is not a manifest")
    return [tuple(line.split("\t")) for line in lines]


def retired(new, old, without=()):
    here = {path.lower() for _, _, path in records(new)}
    found = {(path, size, digest) for manifest in old for digest, size, path in records(manifest)
             if path.lower() not in here and not path.startswith(tuple(f"{folder}/" for folder in without))}
    return "".join(f"{digest}\t{size}\t{path}\n" for path, size, digest in sorted(found))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("new", type=Path)
    parser.add_argument("old", type=Path, nargs="+")
    parser.add_argument("--without", action="append", default=[], metavar="FOLDER")
    args = parser.parse_args()
    LIST.write_text("# Made by scripts/retired_files.py\n" + retired(args.new, args.old, args.without), "ascii")
