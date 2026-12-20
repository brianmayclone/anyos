"""Generate a local Surf fixture and compare a 1024x768 guest capture to Chrome.

Run with an output directory, inject filter.html into a common-base overlay,
open it at 100% in the stock Surf window, then rerun with --guest capture.png.
No external assets, cookies, or network access are needed.
"""
import argparse
import base64
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib

from PIL import Image, ImageChops, ImageStat


def pattern(transparent):
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data)))

    # High contrast hidden RGB exposes incorrect straight-alpha filtering.
    outer = bytes((242, 51, 60, 0 if transparent else 255))
    inner = bytes((40, 114, 252, 255))
    raw = b"".join(b"\0" + b"".join(
        inner if (x - 15)**2 + (y - 15)**2 < 154 else outer for x in range(32)
    ) for y in range(32))
    png = (b"\x89PNG\r\n\x1a\n"
           + chunk(b"IHDR", struct.pack(">IIBBBBB", 32, 32, 8, 6, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    return base64.b64encode(png).decode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--guest", type=Path)
    parser.add_argument("--large", action="store_true",
                        help="Exercise warm large-tile sampling with a retained texture")
    parser.add_argument("--chrome", default="google-chrome")
    args = parser.parse_args()
    root = args.output.resolve()
    root.mkdir(exist_ok=True, parents=True)
    page = root / "filter.html"
    page.write_text('<!DOCTYPE html><body style="margin:0;background:#ffffff">' + "".join(
        f'<img style="display:block;position:absolute;left:{i%3*304}px;top:{i//3*250}px;'
        f'width:300px;height:246px" src="data:image/png;base64,{pattern(i%2)}">'
        for i in range(6)))
    if args.large:
        page.write_text('<!DOCTYPE html><body style="margin:0">' + "".join(
            '<img style="display:block;position:absolute;left:0;top:0;width:880px;height:520px" '
            f'src="data:image/png;base64,{pattern(False)}">' for _ in range(8)))
    reference = root / "chrome.png"
    with tempfile.TemporaryDirectory() as profile:
        subprocess.run([args.chrome, "--headless=new", "--no-first-run",
                        "--disable-background-networking", "--window-size=900,547",
                        "--force-device-scale-factor=1", f"--user-data-dir={profile}",
                        f"--screenshot={reference}", page.as_uri()], check=True)
    if not args.guest:
        return
    chrome = Image.open(reference).convert("RGB")
    surf = Image.open(args.guest).convert("RGB")
    if chrome.size != (900, 547) or surf.size != (1024, 768):
        raise SystemExit("Expected Chrome at 900x547 and guest at 1024x768")
    failed = False
    for i in range(1 if args.large else 6):
        x, y = i % 3 * 304, i // 3 * 250
        w, h = (880, 520) if args.large else (min(300, 900 - x), 246)
        expected = chrome.crop((x, y, x + w, y + h))
        actual = surf.crop((62 + x, 123 + y, 62 + x + w, 123 + y + h))
        diff = ImageChops.difference(expected, actual)
        mean = ImageStat.Stat(diff).mean
        print(f"tile {i}, per-channel mean absolute error {mean}")
        failed |= max(mean) > 1.0
    if failed:
        raise SystemExit("Check viewport position and filtering")


if __name__ == "__main__":
    main()
