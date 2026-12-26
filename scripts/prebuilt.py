#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Finished graphics parts, so that not everyone compiles LLVM and Mesa.

prebuilt.py has NAME            is a finished part listed?
prebuilt.py fetch NAME FOLDER   put a finished part into a new folder
prebuilt.py offer NAME FOLDER   pack a part that was just built, see below
prebuilt.py update LIST         take over the list that the workflow made

GitHub builds the parts from the sources with .github/workflows/parts.yml and
offers them for download. A name contains a checksum of everything the part is
made from. prebuilt.tsv lists the finished ones with the SHA-256 of the archive.
A part that is not listed, not reachable or not intact is built here as usual.
  ANYOS_PREBUILT=0       build everything from the sources
  ANYOS_PARTS_OUT=PATH   collect the parts that were built, with their list
"""
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

LIST = Path(__file__).with_suffix(".tsv")
ADDRESS = "https://github.com/brianmayclone/anyos/releases/download/build-parts"
PROTOCOLS = "=https"
LINE = re.compile(r"([a-z0-9-]+-[0-9a-f]{24,32})\t([0-9a-f]{64})")


def read(path):
    """Checksums of the archives by the names of the parts."""
    if not path.is_file():
        return {}
    lines = [line for line in path.read_text().splitlines() if line and not line.startswith("#")]
    found = [LINE.fullmatch(line) for line in lines]
    if not all(found):
        raise RuntimeError(f"{path.name} has a wrong line")
    return dict(match.groups() for match in found)


def write(path, parts):
    head = "# Finished parts for scripts/prebuilt.py: name, SHA-256 of the archive\n"
    path.write_text(head + "".join(f"{name}\t{digest}\n" for name, digest in sorted(parts.items())))


def file_name(name, digest):
    """Two builds of one part differ, so the checksum is a part of the name."""
    return f"{name}.{digest[:12]}.tar.xz"


def sha256(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def listed(name):
    """The checksum of a finished part that may be used."""
    if os.getenv("ANYOS_PREBUILT") == "0" or os.getenv("ANYOS_AXE_OFFLINE") == "1":
        return None
    return read(LIST).get(name)


def fetch(name, out):
    """Fill the empty folder out. False if the part has to be built."""
    digest = listed(name)
    if not digest:
        return False
    print(f"Downloading a finished part: {name}", flush=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as folder:
        archive = Path(folder) / "part.tar.xz"
        done = subprocess.run(["curl", "--proto", PROTOCOLS, "--proto-redir", PROTOCOLS, "-fsSL", "--retry", "3", "--connect-timeout", "30",
                               "--max-time", "1800", "-o", archive, f"{ADDRESS}/{file_name(name, digest)}"])
        if done.returncode or sha256(archive) != digest:
            print(f"{name} is {'not available' if done.returncode else 'not the expected file'}, so it is built here", flush=True)
            return False
        with tarfile.open(archive) as content:
            content.extractall(out, filter="data")
    return True


def offer(name, folder):
    """Called after a build. Does nothing unless the parts are collected."""
    target = os.getenv("ANYOS_PARTS_OUT")
    if not target:
        return
    target = Path(target)
    target.mkdir(parents=True, exist_ok=True)

    def nobody(entry):
        entry.uid = entry.gid = 0
        entry.uname = entry.gname = ""
        return entry

    part = target / f"{name}.part"
    with tarfile.open(part, "w:xz") as archive:
        archive.add(folder, ".", filter=nobody)
    digest = sha256(part)
    part.rename(target / file_name(name, digest))
    write(target / LIST.name, {**read(target / LIST.name), name: digest})


def kind(name):
    return name.rsplit("-", 1)[0]


def update(path):
    """New parts replace those of the same kind. The others stay as they are."""
    new = read(path)
    kinds = {kind(name) for name in new}
    write(LIST, {**{name: digest for name, digest in read(LIST).items() if kind(name) not in kinds}, **new})


def main():
    match sys.argv[1:]:
        case ["has", name]:
            sys.exit(not listed(name))
        case ["fetch", name, folder]:
            folder = Path(folder)
            folder.parent.mkdir(parents=True, exist_ok=True)
            # The folder appears at once and complete. Another build may do the same.
            with tempfile.TemporaryDirectory(prefix="part-", dir=folder.parent) as work:
                out = Path(work) / "out"
                out.mkdir()
                if not fetch(name, out):
                    sys.exit(1)
                shutil.rmtree(folder, ignore_errors=True)
                try:
                    out.rename(folder)
                except OSError:
                    if not folder.is_dir():
                        raise
        case ["offer", name, folder]:
            offer(name, Path(folder))
        case ["update", path]:
            update(Path(path))
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()
