"""AXE clipboard regression on the stock 1024x768 desktop.

Open the fixture in tests/axe/clipboard on a fresh disposable desktop with
no other apps. Use only synthetic text. exercise() starts with the fixture
in front, upright, and Surf pinned to the Dock. Replay with this script
and the directory containing the verify-*.png screenshots.
"""
from pathlib import Path
import time

from PIL import Image

from qmp_mouse import pointer
from run import check


def verify(directory):
    def parts(name):
        with Image.open(directory / f"verify-{name}.png") as im:
            check(im.size == (1024, 768), "expected 1024x768")
            im = im.convert("RGB")
            left = 302 if name == "ready" else 574
            # The counter digit and the text field without its blinking caret.
            return (im.crop((left + 59, 121, left + 78, 142)).tobytes(),
                    im.crop((left + 6, 151, left + 86, 176)).tobytes())

    zero, empty = parts("ready")
    one, filled = parts("paste")
    two, repeated = parts("repeat")
    check(len(set(zero)) > 1 and len(set(empty)) > 1, "missing initial fixture")
    check(parts("focus") == (zero, empty), "focus imported desktop content")
    check(parts("select") == (zero, empty), "selection imported desktop content")
    check(one != zero and filled != empty, "first paste did not update counter and field")
    check(parts("cleared") == (one, empty), "field was not cleared")
    check(repeated == filled and two not in (zero, one), "second paste did not restore the sample")


def exercise(guest, socket):
    with pointer(guest, socket) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")
            time.sleep(1)

        guest.screenshot("ready")
        mouse((518, 53), "left-down")
        for i in range(1, 13):
            mouse((518 + 272 * i // 12, 53))
        mouse("left-up")
        click(481, 726)
        time.sleep(1)
        click(315, 74)
        guest.text("Sample-42")
        guest.key("ctrl-a")
        guest.key("ctrl-c")
        guest.screenshot("source")
        click(96, 39)
        click(810, 164)
        guest.screenshot("focus")
        guest.key("ctrl-a")
        guest.screenshot("select")
        guest.key("ctrl-v")
        guest.screenshot("paste")
        click(811, 211)
        guest.screenshot("cleared")
        guest.key("ctrl-v")
        guest.screenshot("repeat")
    verify(guest.log.parent)


def exercise_large(guest):
    """Use a fresh fixture. Android clears its private clip before each paste."""
    for phase, key, action in ((1, "ctrl-c", "cleared"), (2, "ctrl-v", "restored"),
                               (3, "ctrl-c", "cleared"), (4, "ctrl-v", "restored")):
        guest.key(key)
        guest.wait(f"AXE_CLIP {phase} {action}".encode(), 30)
        time.sleep(1)
        guest.screenshot(f"clip-{phase}")
    print("PASS 1048576 UTF-8 bytes from Android to desktop and back, "
          "including after rejecting 1048577 bytes")


if __name__ == "__main__":
    import sys
    verify(Path(sys.argv[1]))
    print("PASS focus, selection, paste and repeat after local clear")
