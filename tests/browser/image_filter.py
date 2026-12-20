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
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--rounded", action="store_true",
                       help="Compare rounded shadows, solid pills and thin borders")
    modes.add_argument("--large", action="store_true",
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
    if args.rounded:
        page.write_text("""<!doctype html><body style="margin:0;background:white">
<div style="position:absolute;top:50px;left:106px;width:686px;height:50px;border:1px solid #dadce0;border-radius:26px;box-shadow:0 3px 10px rgba(0,0,0,0.12);background:white"></div>
<div style="position:absolute;top:150px;left:100px;width:150px;height:42px;border-radius:21px;background:#0b57d0"></div>
<div style="position:absolute;top:230px;left:100px;width:160px;height:54px;border-radius:28px;border:1px solid black"></div>
""")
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
    # Restrict the comparison to the arcs rather than diluting the error
    # with the white page or the flat center of each control.
    if args.rounded:
        tiles = [(90, 38, 61, 77), (96, 146, 40, 42), (95, 225, 40, 42)]
    elif args.large:
        tiles = [(0, 0, 880, 520)]
    else:
        tiles = [(x, y, min(300, 900 - x), 246)
                 for y in (0, 250) for x in (0, 304, 608)]
    for i, (x, y, w, h) in enumerate(tiles):
        expected = chrome.crop((x, y, x + w, y + h))
        actual = surf.crop((62 + x, 123 + y, 62 + x + w, 123 + y + h))
        diff = ImageChops.difference(expected, actual)
        mean = ImageStat.Stat(diff).mean
        print(f"tile {i}, per-channel mean absolute error {mean}")
        # A one-pixel black stroke magnifies differences between coverage kernels.
        tolerance = 2.0 if args.rounded and i == 2 else 1.0
        failed |= max(mean) > tolerance
    if failed:
        raise SystemExit("Check viewport position and filtering")


if __name__ == "__main__":
    main()
