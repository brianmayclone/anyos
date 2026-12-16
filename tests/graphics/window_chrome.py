#!/usr/bin/env python3
"""Check window edges, title buttons and page removal on the real desktop."""
import argparse
from pathlib import Path
import sys
import time

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def verify(guest, mouse):
    def capture(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as img:
            return img.convert("RGB")

    # The default 640x400 terminal is initially at (192,182), with 28px chrome.
    frame = capture("terminal")
    for x in (200, 220, 240):
        for y in (189, 202):
            pole = frame.crop((x, y, x + 12, y + 1))
            if pole.getcolors(1) is None:
                raise AssertionError(f"button at {x} leaks outside its bounds at {y}")
        for y in range(190, 202):
            row = [frame.getpixel((x + offset, y)) for offset in range(12)]
            if row != row[::-1] or len(set(row)) == 1 and y in (190, 201):
                raise AssertionError(f"asymmetric or missing button at {x}, {y}")
    for x, step in [(192, 1), (831, -1)]:
        row = [frame.getpixel((x + step*i, 609)) for i in range(13)]
        if len(set(row)) < 4 or row[0] == row[8]:
            raise AssertionError(f"square client content at {x},609")
    print("PASS title button bounds, symmetry and rounded content", flush=True)

    guest.key("alt-r")
    guest.wait(rb"580x64|spawn: '/System/Runner.app'")
    time.sleep(.65)
    guest.enter("settings")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=960x626", 15)
    for i, point in enumerate([(490, 378), (97, 372)]):
        if i:
            mouse.drag(100, 175)  # Return to the taller overview.
        area = (300, 555, 930, 640)
        before = capture(f"overview{i}").crop(area)
        if before.getcolors(7) is not None:
            raise AssertionError("overview has no system details")
        mouse.drag(*point)
        after = capture(f"shorter{i}").crop(area)
        if after.getcolors(1) is None or not ImageChops.difference(before, after).getbbox():
            raise AssertionError("removed system details left pixels below the dock page")
    print("PASS clean page replacement via quick access and sidebar", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/window-chrome")
    with desktop(parser.parse_args()) as pair:
        verify(*pair)
