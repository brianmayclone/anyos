#!/usr/bin/env python3
"""Resolve the build version from VERSION and its Git history without CI."""
import argparse
from pathlib import Path
import re
import subprocess
import sys


def resolve(root, mode="patch"):
    path = root / "VERSION"
    base = path.read_text(encoding="utf-8-sig").strip()
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", base):
        raise ValueError("Invalid VERSION")
    major, minor, patch = map(int, base.split("."))
    if mode in ("major", "minor"):
        # The last number never starts again: the commit of this change gets the next one.
        following = int(resolve(root).rsplit(".", 1)[1]) + 1
        base = f"{major + 1}.0.{following}" if mode == "major" else f"{major}.{minor + 1}.{following}"
        path.write_text(base + "\n", encoding="ascii")
        return base
    if mode == "none" or not (root / ".git").exists():
        return base

    def git(*args):
        return subprocess.check_output(["git", "-C", str(root), *args], text=True).strip()

    if git("rev-parse", "--is-shallow-repository") == "true":
        print("Shallow checkout: using VERSION only. Fetch full history for commit numbering.",
              file=sys.stderr)
        return base
    if git("show", "HEAD:VERSION").lstrip("\ufeff") != base:
        return base  # explicit version change pending its first commit
    anchor = git("log", "-1", "--format=%H", "--", "VERSION")
    count = int(git("rev-list", "--count", anchor + "..HEAD"))
    return f"{major}.{minor}.{patch + count}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["patch", "major", "minor", "none"],
                        nargs="?", default="patch")
    print(resolve(Path(__file__).resolve().parents[1], parser.parse_args().mode))
