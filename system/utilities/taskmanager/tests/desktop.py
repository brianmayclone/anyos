#!/usr/bin/env python3
"""KVM visual smoke test for Activity Monitor on the stock 1024×768 disk.

Run from the repository root with python3 system/utilities/taskmanager/tests/desktop.py.
Uses Pillow, tests/compat/desktop.py and a disposable offline QEMU snapshot.
"""
import argparse
from pathlib import Path
import sys
import time

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[4] / "tests"))
from compat.desktop import desktop, options
from compat.run import check


def run(args):
    with desktop(args) as (guest, mouse):
        def frame(name):
            guest.screenshot(name)
            with Image.open(args.output / f"guest-{name}.png") as shot:
                check(shot.size == (1024, 768), "expected stock display")
                return shot.convert("RGB")

        def launch():
            guest.key("alt-r")
            guest.wait(rb"580x64|spawn: '/System/Runner.app'")
            time.sleep(.65)
            guest.enter("activity")
            guest.wait(rb"first_present tid=\d+ win=\d+ size=960x613", 15)
            time.sleep(.6)

        # A focused dropdown has a slightly brighter background. Compare
        # the letter shapes, excluding the border and the dropdown arrow.
        def interval_changed(before, after):
            return ImageChops.difference(before, after).convert("L").getextrema()[1] > 64

        launch()
        overview = frame("overview")
        interval = (779, 105, 851, 124)
        mouse.drag(854, 112)
        mouse.drag(836, 143)
        chosen = frame("interval").crop(interval)
        check(interval_changed(chosen, overview.crop(interval)), "interval did not change")
        guest.key("alt-f4")
        time.sleep(1)
        launch()
        check(not interval_changed(frame("restored").crop(interval), chosen), "ConfD interval not restored")
        mouse.drag(932, 114)
        paused = frame("paused")
        time.sleep(2)
        content = (32, 81, 992, 694)
        check(paused.crop(content) == frame("steady").crop(content), "paused display changed")

        title = (252, 92, 475, 119)
        titles = {paused.crop(title).tobytes()}
        for name, y in (("processes", 230), ("cpu", 298), ("memory", 366),
                        ("storage", 434), ("network", 502), ("system", 570), ("graphics", 638)):
            mouse.drag(113, y)
            shot = frame(name)
            titles.add(shot.crop(title).tobytes())
            if name == "processes":
                mouse.drag(347, 163)
                for c in "compositor":
                    guest.key(c)
                row = (259, 253, 960, 291)
                filtered = frame("filtered").crop(row)
                check(filtered != shot.crop(row), "process search did not filter")
                mouse.drag(323, 231)
                check(filtered != frame("expanded").crop(row), "group did not expand")
                mouse.drag(323, 231)
                check(filtered == frame("collapsed").crop(row), "group did not collapse")
            elif name == "cpu":
                processor = shot.crop(title)
        check(len(titles) == 8, "sidebar did not reach all eight pages")
        mouse.drag(115, 156)
        mouse.drag(346, 217)
        check(frame("card").crop(title) == processor, "overview card did not navigate")
        mouse.drag(115, 156)
        mouse.drag(989, 692, -498, -297)
        compact = frame("compact")
        swatch = (41, 126, 76, 158)
        check(ImageChops.difference(paused, compact).crop(swatch).getbbox(),
              "resize did not switch layout")
        print("PASS 8 views, search, group toggle, ConfD restart, pause, card and compact layout")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/taskmanager-test")
    run(parser.parse_args())
