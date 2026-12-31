#!/usr/bin/env python3
"""Regenerate the offline desktop search index and the choice of icons from Debian
AppStream data. A package can hold several programs. The one that is named like
the package counts, otherwise the first."""
import argparse
import gzip
from pathlib import Path
import re

import yaml


CATEGORIES = {
    "Audio": "audio", "AudioVideo": "media", "Graphics": "graphics",
    "Video": "media", "Game": "games", "Development": "dev",
    "Network": "network", "Office": "office", "System": "system",
    "Education": "education", "Science": "education", "Utility": "utils",
}


def program_rank(entry):
    """Lower wins. Keep archive order for ties, including unnamed helpers."""
    package = entry["Package"]
    stem = str(entry.get("ID", "")).removesuffix(".desktop").rsplit(".", 1)[-1]
    title = " ".join(str(entry.get("Name", {}).get("C", "")).lower().split())
    if package in (stem.lower(), title.replace(" ", "-")):
        return 0
    if package == title.replace(" ", ""):
        return 1
    return 2


def generate(data, icons):
    entries = yaml.load_all(data, Loader=getattr(yaml, "CSafeLoader", yaml.SafeLoader))
    if next(entries).get("Origin") != "debian-bookworm-main":
        raise ValueError("Expected the Debian bookworm main archive")
    rows = {}
    for entry in entries:
        if not entry or entry.get("Type") != "desktop-application":
            continue
        package = entry.get("Package", "")
        if not re.fullmatch(r"[a-z0-9][a-z0-9.+-]{1,95}", package):
            raise ValueError(f"Unexpected package name {package!r}")
        category = next((v for k, v in CATEGORIES.items() if k in entry.get("Categories", [])), "utils")
        title = " ".join(str(entry.get("Name", {}).get("C", package)).split())
        cached = (entry.get("Icon") or {}).get("cached") or [{}]
        rows.setdefault(package, []).append((program_rank(entry), title or package, category, cached[0].get("name", "")))
    with open(icons, "w", encoding="utf-8") as output:
        for package, programs in sorted(rows.items()):
            # The sort is stable, so the first program stays in front.
            _, title, category, icon = min(programs, key=lambda program: program[0])
            print(package, title, category, sep="\t")
            if icon and len({program[3] for program in programs}) > 1:
                output.write(f"{package}\t{icon}\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("components", type=Path)
    parser.add_argument("icons", type=Path, help="Output: icon of each package with several programs")
    args = parser.parse_args()
    with gzip.open(args.components, "rt", encoding="utf-8") as data:
        generate(data, args.icons)
