"""Refresh a clean English 1024x768 Store without external network access.

Use --nvme --base build/common-base/clean --output build/offline-refresh.
Set TEST_APKG to inject a matching command. With an empty list, also
check the error after disconnecting the emulated link.
Set TEST_CACHED_UPDATE=1 to keep a known update available during failure.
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
from store_versions import check_update, fixture as versions, run_guest

CACHED = os.environ.get("TEST_CACHED_UPDATE") == "1"


def fixture(work):
    command = os.environ.get("TEST_APKG")
    files = versions(work) if CACHED else []
    if command:
        files.append((Path(command).resolve(), "/System/bin/apkg"))
    return files


# Thresholded English Updates messages from the checked 1024x768 guest.
EMPTY = "1558443cb9f5a07a5aa9b240c51ebb34bd8340ec58cd846d0bffadf7694a9af6"
FAILED = "d9811e43d36e81d5e4e0e18923fe879a47538abd0825becc5c1343f54a2ae3c0"
DISCONNECTED = "e679d18bfde1cf3915ae00bee2154402a18a0c0afa4ad0d42dcd0320496f9e08"
STATUS = "bed623cb75a67119bdee9d91989de55c6ac5f6cb0bb0094171919ef3b18d834e"


def message(image, box=(246, 175, 620, 199)):
    line = image.crop(box).convert("L")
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
    before = capture("updates")
    if not CACHED:
        check(message(before) == EMPTY, "expected No updates available")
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
    after = capture("after")
    rows = (254, 181, 810, 312)
    if CACHED:
        # A nonempty Updates list shows the failure only in the status bar.
        bar = (246, 640, 520, 678)
        check(message(before, bar) != STATUS and message(after, bar) == STATUS,
              "expected refresh failure in status bar")
        check(before.crop(rows) == after.crop(rows), "cached update list changed")
        click(340, 210)
        check_update(capture("cached-detail").crop((690, 340, 963, 437)))
        click(278, 94)
        check(capture("cached-back").crop(rows) == before.crop(rows), "cached update lost")
        print("PASS offline refresh retained installed 2.0.0 and available 3.0.0")
        return

    check(message(after) == FAILED, "expected Failed to update index")
    click(110, 222)
    listing = capture("installed").crop(rows)
    click(340, 210)
    check(capture("detail").crop(rows) != listing, "first installed detail did not open")
    click(278, 94)
    check(capture("returned").crop(rows) == listing, "Back did not restore Installed")
    click(110, 184)
    check(message(capture("revisited")) == FAILED, "refresh error disappeared on return")
    print("PASS offline refresh failed visibly and Installed remained usable")

    # The same failed refresh should give connection advice if the link
    # goes down while the user is browsing installed apps.
    click(110, 222)
    guest.send("set_link n0 off")
    time.sleep(3)
    click(110, 184)
    check(message(capture("disconnected")) == DISCONNECTED,
          "expected Check your internet connection and try again")
    print("PASS disconnected Updates showed connection advice")


if __name__ == "__main__":
    run_guest(__doc__, fixture, exercise)
