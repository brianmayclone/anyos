#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Overlapping child windows of Windows programs are drawn in their order.

Build the programs with build-pe-sibling-order.sh and put them into the image.
Name their places in the guest with --program. Each shows a red strip of 400 x 100 pixels when all is right.
"""
import argparse
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from PIL import Image
from compat.desktop import desktop, options
from compat.run import check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/test-wxe-siblings")
    parser.add_argument("--program", action="append", required=True)
    args = parser.parse_args()
    with desktop(args) as (guest, _):
        for program in map(Path, args.program):
            guest.enter(f"wxe run {program}")
            guest.wait(rb"first_present tid=\d+ win=\d+ size=400x\d+")
            time.sleep(2)
            guest.screenshot(program.stem)
            with Image.open(guest.log.with_name(f"{guest.log.stem}-{program.stem}.png")) as screen:
                colors = dict((c, n) for n, c in screen.convert("RGB").getcolors(1 << 24))
            red, blue = colors.get((255, 0, 0), 0), colors.get((0, 0, 255), 0)
            check(red >= 400 * 100 * 98 // 100 and not blue, f"{program.name}: red {red}, blue {blue}")
            guest.key("q")
            guest.wait(rb"wxe run: process \d+ exited with 0\b")
            time.sleep(1)  # until the terminal has the keyboard again
    print("PASS order of overlapping child windows")


if __name__ == "__main__":
    main()
