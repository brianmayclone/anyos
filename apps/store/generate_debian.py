#!/usr/bin/env python3
"""Regenerate the offline desktop search index from Debian AppStream data."""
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


def generate(data):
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
        rows.setdefault(package, (title or package, category))
    for package, (title, category) in sorted(rows.items()):
        print(package, title, category, sep="\t")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("components", type=Path)
    args = parser.parse_args()
    with gzip.open(args.components, "rt", encoding="utf-8") as data:
        generate(data)
