# SPDX-License-Identifier: MIT
"""Inspect local MT792x firmware pairs without installing them."""

import argparse
from hashlib import sha256
from pathlib import Path
import subprocess

from model import MT7921, MT7922, MT7925, patch_sections, ram_regions


def read_image(path: Path) -> bytes:
    if path.is_file():
        return path.read_bytes()
    return subprocess.check_output(["zstd", "-dc", "--", str(path) + ".zst"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="MediaTek firmware directory (.bin or .bin.zst)")
    args = parser.parse_args()
    for chip in (MT7921, MT7922, MT7925):
        patch = read_image(args.directory / chip.patch)
        ram = read_image(args.directory / chip.ram)
        print(chip.name, "patch sections", patch_sections(patch), "RAM downloads", ram_regions(chip, ram))
        for filename, image in ((chip.patch, patch), (chip.ram, ram)):
            print(sha256(image).hexdigest(), filename)


if __name__ == "__main__":
    main()
