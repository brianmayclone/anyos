#!/usr/bin/env python3
"""Render the two local RTL fixtures with surf-host, without starting a guest."""
import argparse
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from PIL import Image

import guest_arabic
import guest_bidi_fragments
from guest_writing_systems import marker


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="path to the surf-host executable")
    parser.add_argument("--output", type=Path, help="new directory for the two screenshots")
    args = parser.parse_args()
    if args.output:
        args.output.mkdir(parents=True)
    failures = []
    with TemporaryDirectory() as tmp:
        for name, body, inspect in [
            ("arabic", guest_arabic.page(), guest_arabic.inspect),
            ("fragments", guest_bidi_fragments.PAGE, guest_bidi_fragments.inspect),
        ]:
            page = Path(tmp) / (name + ".html")
            page.write_bytes(body)
            screenshot = (args.output or Path(tmp)) / (name + ".png")
            subprocess.run([args.binary.resolve(strict=True), page.as_uri(),
                            "--width", "900", "--height", "544", "--delay", "100",
                            "--screenshot", screenshot], check=True, timeout=30)
            with Image.open(screenshot) as image:
                frame = image.convert("RGB")
            box = marker(frame)
            if box != (0, 0, 720, 8):
                failures.append(f"{name}: unexpected page marker {box}")
                continue
            try:
                inspect(frame, box)
            except RuntimeError as error:
                failures.append(f"{name}: {error}")
    if failures:
        raise SystemExit("\n".join(failures))
    print("PASS Arabic forms, styled RTL fragments and digit order")


if __name__ == "__main__":
    main()
