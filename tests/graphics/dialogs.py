#!/usr/bin/env python3
"""Exercise the shared anyUI dialogs on the offline 1024x768 desktop.

The test writes only to QEMU's disposable snapshot. Run from the repository
root with python3 tests/graphics/dialogs.py after building the UEFI image.
"""
import argparse
from pathlib import Path
import re
import sys
import time

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options
from compat.run import check


def capture(guest, name):
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"guest-{name}.png")) as image:
        return image.convert("RGB")


def accent(image, x, y):
    red, green, blue = image.getpixel((x, y))
    return red < 60 and green > 80 and blue > 230


def first_line(image):
    # Count the editor's light text, excluding the blue caret and gutter.
    return sum(min(image.getpixel((x, y))) > 120
               for y in range(204, 222) for x in range(192, 240))


def exercise(guest, mouse):
    for char in "/Applications/Notepad.app":
        guest.key("shift-" + char.lower() if char.isupper()
                  else {".": "dot", "/": "shift-7"}.get(char, char))
    guest.key("ret")
    startup = guest.wait(rb"\[permdialog\] entering event loop|first_present .*size=700x500", 20)
    if startup.endswith(b"entering event loop"):
        guest.key("ret")
        guest.wait(rb"first_present .*size=700x500", 20)
    time.sleep(.5)
    mouse.drag(485, 300)
    for char in "test":
        guest.key(char)
    guest.key("ctrl-s")
    save = capture(guest, "save")
    check(accent(save, 809, 645), "missing primary action above the dock")
    # Longer than the short readdir record's 56 bytes. Verify Open returns
    # the same full path that Save wrote, including the final extension.
    filename = "dialog-name-longer-than-the-legacy-directory-record-width.txt"
    path = re.escape(("/Applications/Notepad.app/" + filename).encode())
    guest.enter(filename)
    guest.wait(rb"path=" + path + rb" size=4 ", 10)
    saved = capture(guest, "saved")
    check(first_line(saved) > 40, "missing editor content")
    guest.key("ctrl-n")
    check(first_line(capture(guest, "blank")) < 8, "expected a blank document")

    guest.key("ctrl-o")
    opened = capture(guest, "open")
    check(not accent(opened, 809, 645), "Open must be disabled until a file is selected")
    guest.key("end")
    selected = capture(guest, "selected")
    check(accent(selected, 809, 645), "End should select the last file and enable Open")
    guest.key("ret")
    loaded = capture(guest, "loaded")
    title = (425, 137, 600, 156)
    check(saved.crop(title).tobytes() == loaded.crop(title).tobytes(), "wrong file reopened")
    check(first_line(loaded) > 40, "empty document after reopening")

    guest.key("ctrl-o")
    time.sleep(.6)
    mouse.drag(185, 325)  # Root
    root = capture(guest, "root")
    check(root.crop((330, 260, 440, 412)).tobytes()
          != opened.crop((330, 260, 440, 412)).tobytes(), "sidebar did not navigate")
    guest.key("esc")
    time.sleep(.4)
    mouse.drag(465, 340, button="right")
    with mouse.at(499, 452):
        menu = capture(guest, "menu")
        check(accent(menu, 575, 450) and not accent(menu, 575, 357),
              "expected one highlighted menu item")
        guest.key("ret")  # Select All, using the hovered command
    time.sleep(.35)
    guest.key("x")
    guest.key("ctrl-s")
    capture(guest, "replaced")
    guest.wait(rb"path=" + path + rb" size=1 ", 10)
    check(not re.search(rb"KERNEL PANIC|EXCEPTION:|\[FATAL\]|panicked at", guest.log.read_bytes()),
          "guest reported a fault")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/dialogs")
    args = parser.parse_args()
    with desktop(args) as (guest, mouse):
        exercise(guest, mouse)
    print("PASS anyUI save, open, selection, sidebar, cancel, popup and text replacement")


if __name__ == "__main__":
    main()
