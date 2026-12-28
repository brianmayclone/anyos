#!/usr/bin/env python3
"""Stop a release whose programs are older than their sources.

check_built.py BUILD: cargo writes next to every program a list of the sources
it was made of (NAME.d). Nothing in a list may be newer than its program, and
nothing that the build made of a program may be older than it.
"""
import os
import re
import subprocess
import sys
from pathlib import Path


# Where the rules in cmake/ let cargo work. Tests have folders of their own.
FOLDERS = ("kernel", "user-target", "dll-target", "shlib-target", "drv-target", "drivers/*")


def lists(build):
    """Every program and library that cargo made for the image, with its sources."""
    found = [p for folder in FOLDERS for p in build.glob(f"{folder}/*-anyos*/release/*.d")]
    for path in sorted(found):
        text = path.read_text()
        target, _, rest = text.split("\n", 1)[0].partition(": ")
        yield Path(target.replace("\\ ", " ")), [Path(s.replace("\\ ", " ")) for s in re.split(r"(?<!\\) ", rest) if s]


def made_of(build, programs):
    """What ninja makes of each program: pairs of program and result."""
    out = subprocess.run(["ninja", "-C", str(build), "-t", "targets", "all"], check=True, capture_output=True, text=True).stdout
    known = {line.rsplit(": ", 1)[0] for line in out.splitlines()}
    names = [n for n in (os.path.relpath(p, build) for p in programs) if n in known]
    if not names:
        return
    out = subprocess.run(["ninja", "-C", str(build), "-t", "query", *names], check=True, capture_output=True, text=True).stdout
    program, outputs = None, False
    for line in out.splitlines():
        if line and not line.startswith(" "):
            program, outputs = build / line.rstrip(":"), False
        elif line.startswith("  outputs:"):
            outputs = True
        elif outputs and line.startswith("    "):
            yield program, build / line.strip()


def check(build):
    build = Path(build).resolve()
    wrong, programs = [], []
    for program, sources in lists(build):
        if program.suffix == ".rlib" or not program.exists() or not sources:
            continue
        # A list with vanished sources belongs to a program that is no longer built.
        if not all(s.exists() for s in sources):
            continue
        programs.append(program)
        made = program.stat().st_mtime_ns
        newer = [s for s in sources if s.is_file() and s.stat().st_mtime_ns > made]
        if newer:
            wrong.append(f"{program.relative_to(build)} is older than {newer[0]}" + (f" and {len(newer) - 1} more" if newer[1:] else ""))
    for program, result in sorted(set(made_of(build, programs))):
        shipped = "sysroot" in result.parts or result.suffix in (".iso", ".so", ".drv")
        if shipped and result.is_file() and result.stat().st_mtime_ns < program.stat().st_mtime_ns:
            wrong.append(f"{result.relative_to(build)} is older than {program.relative_to(build)}")
    return len(programs), wrong


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    count, wrong = check(sys.argv[1])
    for line in wrong:
        print(line)
    if wrong or not count:
        sys.exit(f"{len(wrong)} of {count} programs are not up to date. Build again in an empty folder.")
    print(f"{count} programs are up to date with their sources")
