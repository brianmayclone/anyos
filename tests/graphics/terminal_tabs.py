#!/usr/bin/env python3
"""Check the first 28 rows of a real terminal after partial repaints and resizes."""
import argparse
from pathlib import Path
import sys
from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def verify(guest, mouse):
    def shot(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    # The 640x400 client starts at (192,210). The title and caret blink
    # outside this rectangle. Include the active label and add-tab button.
    initial = shot("baseline")
    strip = (192, 210, 832, 238)
    tabs = initial.crop(strip)
    if tabs.crop((6, 4, 58, 24)).convert("L").getextrema()[1] < 130:
        raise AssertionError("active tab label missing before resize")

    def compare(name, extra=0, covered=False):
        frame = shot(name)
        width = 480 if covered else 612
        original = tabs.crop((0, 0, width, 28))
        actual = frame.crop((192, 210, 192 + width, 238))
        diff = ImageChops.difference(original, actual).getbbox()
        if diff:
            raise AssertionError(f"{name}: tab strip changed at {diff}")
        if not covered:
            expected = tabs.crop((612, 0, 640, 28))
            add_button = frame.crop((804 + extra, 210, 832 + extra, 238))
            if ImageChops.difference(expected, add_button).getbbox():
                raise AssertionError(f"{name}: add button missing at width {640 + extra}")
        print("PASS", name, flush=True)

    guest.enter("/system/wifimon")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=320x", 12)
    compare("menu", covered=True)
    mouse.drag(830, 500)
    guest.key("esc")
    compare("edge-click")
    mouse.drag(830, 500, dx=72)
    compare("grow", 72)
    mouse.drag(902, 500, dx=-72)
    compare("restore")
    mouse.drag(410, 380, button="right")
    guest.key("esc")
    guest.key("a")
    guest.key("backspace")
    compare("partial")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/terminal-tabs")
    with desktop(parser.parse_args()) as pair:
        verify(*pair)
