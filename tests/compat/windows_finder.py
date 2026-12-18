"""Offline desktop regression for WXE startup and Finder associations.

Use an isolated image with only Mosaic Demo.ExE and Package Demo.MsI in
/check, in the default Finder list view. Supply a real MSI database locally.
This test expects the stock image without an MSI execution engine.
"""
import argparse
from pathlib import Path
import re
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from compat.run import check


def double_click(mouse, row):
    with mouse.at(377, row) as (_, press):
        for down in (True, False, True, False):
            press("left", down)
            time.sleep(.075)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/test-wxe-finder")
    args = parser.parse_args()
    with desktop(args, login=False, extra_devices=("usb-ehci", "usb-tablet")) as (guest, mouse):
        guest.login(False, standard_user=True)
        boot = guest.log.read_bytes()
        ready = boot.find(b"wxe: offline runtime ready")
        check(0 <= ready < boot.find(b"authentication complete, uid=1000"),
              "WXE was not ready before the test user's session")
        guest.open_terminal()
        guest.enter("/applications/finder.app/finder /check")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=750x480")
        time.sleep(1)
        double_click(mouse, 280)
        guest.wait(rb"WXE cannot install this MSI yet")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=432x148")
        guest.screenshot("msi")
        mouse.drag(663, 453)
        time.sleep(.6)
        double_click(mouse, 252)
        guest.wait(rb"wxe spawn: '/check/Mosaic Demo.ExE'")
        guest.wait(rb"first_present tid=\d+ win=\d+ size=800x552")
        guest.screenshot("exe")
        guest.key("q")
        guest.wait(rb"wxe run: process \d+ exited with 0\b")
        check(not re.search(rb"wxe: setting up drive C:", guest.log.read_bytes()),
              "Finder repeated offline setup")
    print("PASS offline WXE startup and Finder EXE/MSI dispatch")


if __name__ == "__main__":
    main()
