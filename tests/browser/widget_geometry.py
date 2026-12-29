"""Measure the public test notice in archived 1024x768 Surf screenshots."""
import argparse
from pathlib import Path

from PIL import Image


def measure(image, scale):
    if image.size != (1024, 768):
        raise ValueError("Expected a 1024x768 desktop capture")
    # Keep desktop controls out of the sample. The widget is 300 CSS pixels
    # wide, with its status circle in the first 50 CSS pixels.
    pixels = image.convert("RGB").load()
    x0 = int(8 * scale)
    width = int(300 * scale)
    rows = range(int(222 * scale), int(300 * scale))
    green = {}
    border = None
    for y in rows:
        for x in range(x0, int(58 * scale)):
            r, g, b = pixels[x, y]
            if g > 110 and g > r + 75 and g > b + 50:
                green.setdefault(y, []).append(x)
        red = 0
        for x in range(x0, x0 + width):
            r, g, b = pixels[x, y]
            red += r > g + 90 and r > b + 90
        if border is None and red >= width * .95:
            border = y
    if not green or border is None:
        raise ValueError("Missing green region or notice border")
    left = min(row[0] for row in green.values())
    diameter = max(row[-1] for row in green.values()) - left + 1
    # Count white only inside each green scanline, away from the light page.
    white = sum(pixels[x, y] == (255, 255, 255)
                for y, row in green.items() for x in range(row[0], row[-1]))
    return left, min(green), diameter, max(green) + 1, border, white


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    print("sample left top width green_end notice_top white_pixels")
    for code, scale in (("2", 1.5), ("3", 2)):
        for theme in ("d", "l"):
            for seconds in (6, 15, 40):
                tag = f"{theme}{code}-{seconds}"
                with Image.open(args.directory / f"verify-{tag}.png") as image:
                    print(tag, *measure(image, scale))


if __name__ == "__main__":
    main()
