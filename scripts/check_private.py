#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Stop a release that names the person or the computer that built it.

check_private.py PATH...   look into files and folders, also packed ones
check_private.py --add WORD PATH...

It looks for the home folder, the account, the computer's name and the address
in the settings of git. Nothing it finds is repeated in the output, only where.
"""
import bz2
import getpass
import gzip
import io
import lzma
import mmap
import os
import re
import socket
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path

# Accounts and computers that name nobody.
COMMON = {"root", "user", "build", "builder", "runner", "ubuntu", "debian", "localhost", "anyos", "admin", "test", "home"}
DEPTH = 4


def private_words():
    """What must not be in a release, with a name for the report."""
    words = {}
    home = os.path.expanduser("~").rstrip("/")
    if home.count("/") >= 2:
        words["home folder"] = home
    for label, word in (("account", getpass.getuser()), ("computer", socket.gethostname().split(".")[0])):
        if len(word) >= 4 and word.lower() not in COMMON:
            words[label] = word
    mail = subprocess.run(["git", "config", "--global", "user.email"], capture_output=True, text=True).stdout.strip()
    if "@" in mail and not mail.endswith(".invalid"):
        words["mail address"] = mail
    return words


def patterns(words):
    """The words in the encodings of programs, not as a part of longer words."""
    found = []
    for label, word in words.items():
        for encoding, zero in (("utf-8", b""), ("utf-16-le", rb"\x00")):
            letter = rb"[A-Za-z0-9]" + zero
            before = rb"(?<!" + letter + rb")" if label != "home folder" else b""
            found.append((label, re.compile(before + re.escape(word.encode(encoding)) + rb"(?!" + letter + rb")", re.I)))
    return found


def unpacked(data, name):
    """The parts of an archive. Nothing for other files."""
    head = bytes(data[:6])
    if head[:2] == b"\x1f\x8b":
        opener = gzip.open
    elif head[:3] == b"BZh":
        opener = bz2.open
    elif head == b"\xfd7zXZ\x00":
        opener = lzma.open
    elif head[:4] == b"\x28\xb5\x2f\xfd":
        yield name + " (unpacked)", subprocess.run(["zstd", "-dc"], input=bytes(data), stdout=subprocess.PIPE, check=True).stdout
        return
    elif head[:4] == b"PK\x03\x04":
        with zipfile.ZipFile(io.BytesIO(bytes(data))) as archive:
            for entry in archive.infolist():
                if not entry.flag_bits & 1:
                    yield f"{name}: {entry.filename}", archive.read(entry)
        return
    else:
        if bytes(data[257:262]) == b"ustar":
            with tarfile.open(fileobj=io.BytesIO(bytes(data))) as archive:
                for entry in archive:
                    # The owner stands in the archive itself, which was searched already.
                    if entry.isfile():
                        yield f"{name}: {entry.name}", archive.extractfile(entry).read()
        return
    with opener(io.BytesIO(bytes(data))) as file:
        yield name + " (unpacked)", file.read()


def search(data, name, wanted, depth=0):
    for label in dict.fromkeys(label for label, pattern in wanted if pattern.search(data)):
        yield name, label
    if depth < DEPTH:
        try:
            for inner, content in unpacked(data, name):
                yield from search(content, inner, wanted, depth + 1)
        except (OSError, EOFError, lzma.LZMAError, zipfile.BadZipFile, tarfile.TarError, subprocess.CalledProcessError,
                NotImplementedError, RuntimeError) as error:
            # A file can look like an archive without being one. Its bytes were searched.
            print(f"note: {name} was not unpacked ({type(error).__name__})")


def files(paths):
    for path in map(Path, paths):
        if path.is_dir():
            yield from (p for p in sorted(path.rglob("*")) if p.is_symlink() or p.is_file())
        elif path.exists():
            yield path
        else:
            sys.exit(f"{path} does not exist")


def check(paths, words):
    wanted, count, found = patterns(words), 0, []
    for path in files(paths):
        count += 1
        found += search(os.fsencode(str(path.name)), f"name of a file in {path.parent.name}", wanted, DEPTH)
        if path.is_symlink():
            found += search(os.fsencode(os.readlink(path)), f"{path} (link)", wanted, DEPTH)
        elif path.stat().st_size:
            with path.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
                found += search(data, str(path), wanted)
    return count, found


def main():
    args, words = sys.argv[1:], private_words()
    while args[:1] == ["--add"]:
        words[f"word {len(words) + 1}"] = args[1]
        args = args[2:]
    if not args or args[0].startswith("-"):
        sys.exit(__doc__)
    if not words:
        sys.exit("There is no account or home folder to look for. Give one with --add.")
    count, found = check(args, words)
    for name, label in found:
        print(f"{label} in {name}")
    if found or not count:
        sys.exit(f"{len(found)} private entries in {count} files. This must not be published.")
    print(f"{count} files name neither the builder nor the computer ({', '.join(words)})")


if __name__ == "__main__":
    main()
