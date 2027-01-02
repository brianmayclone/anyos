"""Refresh a clean English 1024x768 Store without external network access.

Use --nvme --base build/common-base/clean --output build/offline-refresh.
The emulated link stays up. Set TEST_APKG to inject a matching command.
No package installation or agreement is required.
"""
import hashlib
import os
from pathlib import Path
import re
import time

from PIL import Image

from run import check
from store_keyboard import launch
from store_versions import run_guest


def fixture(work):
    command = os.environ.get("TEST_APKG")
    return [(Path(command).resolve(), "/System/bin/apkg")] if command else []


# Thresholded English Updates messages from the checked 1024x768 guest.
EMPTY = "1558443cb9f5a07a5aa9b240c51ebb34bd8340ec58cd846d0bffadf7694a9af6"
FAILED = "d9811e43d36e81d5e4e0e18923fe879a47538abd0825becc5c1343f54a2ae3c0"


def message(image):
    line = image.crop((246, 175, 620, 199)).convert("L")
    mask = line.point(lambda c: 255 if c > 95 else 0)
    return hashlib.sha256(mask.tobytes()).hexdigest()


def exercise(guest, mouse):
    def capture(label):
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    def click(x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))
        time.sleep(1)

    store = launch(guest, True)
    click(110, 184)
    check(message(capture("updates")) == EMPTY, "expected No updates available")
    start = guest.log.stat().st_size
    click(95, 659)
    spawn = rb"spawn: '/System/bin/apkg' -> T(\d+) "
    guest.wait(spawn, 15)
    match = re.search(spawn, guest.log.read_bytes()[start:])
    check(match is not None, "Refresh did not start apkg")
    exited = rb"exit: tid=" + match[1] + rb" parent=" + store + rb" code=(-?\d+) "
    result = re.search(exited, guest.wait(exited, 45))
    check(result[1] == b"1", f"offline apkg exited with {result[1]!r}")
    time.sleep(2)
    check(message(capture("after")) == FAILED, "expected Failed to update index")

    rows = (254, 181, 810, 312)
    click(110, 222)
    listing = capture("installed").crop(rows)
    click(340, 210)
    check(capture("detail").crop(rows) != listing, "first installed detail did not open")
    click(278, 94)
    check(capture("returned").crop(rows) == listing, "Back did not restore Installed")
    click(110, 184)
    check(message(capture("revisited")) == FAILED, "refresh error disappeared on return")
    print("PASS offline refresh failed visibly and Installed remained usable")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
