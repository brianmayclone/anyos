#!/usr/bin/env python3
"""Runs small ARM64 programs on this Linux host, or in anyOS with --image."""
import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

import guest

PROGRAMS = ("fpcr",)


def build(out):
    for name in PROGRAMS:
        subprocess.run(["clang", "-O2", "-Wall", "-Werror", "-static", "-pthread", guest.HERE / f"{name}.c", "-o", out / name], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    guest.add_options(parser)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lxe-") as folder:
        work = Path(folder)
        if options.image:
            return int(guest.run(work, options, "check", build, [(name,) for name in PROGRAMS]))
        build(work)
        return int(any([subprocess.run([work / name], timeout=60).returncode for name in PROGRAMS]))


if __name__ == "__main__":
    sys.exit(main())
