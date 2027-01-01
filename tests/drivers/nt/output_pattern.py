# SPDX-License-Identifier: MIT
"""Generate the ordered WDDM test picture for a specified output mode."""
import argparse
from pathlib import Path

from PIL import Image


def picture(width, height, *, x_offset=0):
    """RGB bytes of abi::test_point, independent of any capture or surface layout."""
    if not (1 <= width <= 4096 and 1 <= height <= 4096) or width * height == 1:
        raise ValueError("expected a nonuniform panel mode up to 4096x4096")
    blue = bytes((x + x_offset) & 255 for x in range(width))
    row = bytearray(width * 3)
    row[2::3] = blue
    pixels = bytearray()
    for y in range(height):
        green = y & 255
        row[1::3] = bytes([green]) * width
        row[0::3] = blue.translate(bytes(x ^ green for x in range(256)))
        pixels.extend(row)
    return Image.frombytes("RGB", (width, height), bytes(pixels))


def generate(directory, width, height):
    image = picture(width, height)
    directory.mkdir(parents=True, exist_ok=False)
    for turn in (1, 2):
        if turn == 2:
            image = picture(width, height, x_offset=64)
        with (directory / f"expected-{turn}.png").open("xb") as file:
            image.save(file, format="PNG")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("directory", type=Path, help="new directory for both references")
    cli.add_argument("width", type=int)
    cli.add_argument("height", type=int)
    args = cli.parse_args()
    generate(args.directory, args.width, args.height)
