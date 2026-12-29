#!/usr/bin/env python3
"""Check the title action, automatic tab strip, resizing and partial repaints."""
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

    # Default 640x400 client. The first lines should move by one strip
    # height when the second tab opens, then return to the same pixels.
    initial = shot("baseline")
    welcome = initial.crop((196, 214, 560, 250))
    button = initial.crop((799, 187, 817, 205))
    for image in (welcome, button):
        low, high = image.convert("L").getextrema()
        if high - low < 50:
            raise AssertionError("missing welcome text or title action")

    mouse.drag(808, 196)
    with mouse.at(470, 380):
        pass
    opened = shot("opened")
    if not ImageChops.difference(welcome, opened.crop((196, 214, 560, 250))).getbbox():
        raise AssertionError("title action did not open a second tab")
    guest.key("ctrl-tab")
    two = shot("two-tabs")
    if ImageChops.difference(welcome, two.crop((196, 250, 560, 286))).getbbox():
        raise AssertionError("first tab contents did not move below the strip")
    tabs = two.crop((192, 210, 832, 238))
    mouse.drag(577, 228)
    restored = shot("one-tab")
    if ImageChops.difference(welcome, restored.crop((196, 214, 560, 250))).getbbox():
        raise AssertionError("closing the second tab did not restore the full canvas")

    guest.key("ctrl-shift-t")
    shot("shortcut")
    guest.key("ctrl-tab")
    with mouse.at(470, 380):
        pass

    def compare(name, extra=0, covered=False):
        frame = shot(name)
        width = 460 if covered else 612  # exclude the popup shadow
        # A foreground command temporarily replaces the first caption.
        left = 205 if covered else 0
        original = tabs.crop((left, 0, width, 28))
        actual = frame.crop((192 + left, 210, 192 + width, 238))
        diff = ImageChops.difference(original, actual).getbbox()
        if diff:
            raise AssertionError(f"{name}: tab strip changed at {diff}")
        if not covered:
            add_button = frame.crop((799 + extra, 187, 817 + extra, 205))
            if ImageChops.difference(button, add_button).getbbox():
                raise AssertionError(f"{name}: add button missing at width {640 + extra}")
        print("PASS", name, flush=True)

    compare("keyboard")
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

    # Verify both transitions, so a dropped shortcut or click cannot pass
    # merely because the same prompt stayed on screen.
    def tab_count(name, count, active):
        for _ in range(8):
            frame = shot(name)
            # At 640 pixels, each of the first three tabs has a 203 px pitch.
            for index in range(3):
                x = 200 + 203 * index
                label = frame.crop((x, 218, x + 64, 236)).convert("L")
                lo, hi = label.getextrema()
                if (hi - lo > 30) != (index < count):
                    break
                selected = frame.getpixel((x + 80, 228)) != frame.getpixel((822, 228))
                if selected != (index == active):
                    break
            else:
                return frame
        raise AssertionError(f"{name}: expected {count} tabs with index {active} active")

    mouse.drag(470, 380)
    guest.key("ctrl-shift-t")
    tab_count("three", 3, 2)
    guest.key("ctrl-shift-tab")
    before = tab_count("middle", 3, 1)
    mouse.drag(374, 228)
    with mouse.at(470, 380):
        pass
    after = tab_count("left-closed", 2, 0)
    # The formerly active middle caption must move to the first slot.
    caption = before.crop((405, 218, 470, 236))
    if ImageChops.difference(caption, after.crop((202, 218, 267, 236))).getbbox():
        raise AssertionError("closing the left tab changed the active session")
    print("PASS left-closed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/terminal-tabs")
    with desktop(parser.parse_args(), extra_devices=("usb-ehci", "usb-tablet")) as pair:
        verify(*pair)
