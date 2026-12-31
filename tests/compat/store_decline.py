#!/usr/bin/env python3
"""Check first-use terms and decline them on a fresh English 1024x768 desktop.

Runs offline with Pillow. Never checks the consent box or clicks Accept.
"""
import re
import tempfile
import time
from pathlib import Path

from PIL import Image

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check
from store_keyboard import launch


def exercise(guest, mouse):
    def page(name, tab_y=None):
        if tab_y is not None:
            mouse((110, tab_y), "left-down", "left-up")
        mouse((950, 725))
        time.sleep(.8)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    def terms(image):
        # Exclude focus outlines, scrollbars, the pointer and the clock.
        return [image.crop(box) for box in (
            (245, 85, 935, 124), (263, 140, 938, 305), (245, 603, 965, 685)
        )]

    offset = guest.log.stat().st_size
    first = launch(guest, True)
    initial = page("terms")
    title, body, buttons = terms(initial)
    check(sum(body.convert("L").histogram()[150:]) > 1200, "missing text")

    def maintenance(name, tab_y):
        before = page(name, tab_y)
        search = (42, 88, 212, 123)
        guest.key("ctrl-f")
        focused = page(name + "-shortcut")
        check(focused.crop(search) == before.crop(search), f"disabled search focused on {name}")
        guest.text("putty")
        typed = page(name + "-typed")
        check(typed.crop(search) == before.crop(search), f"disabled search changed on {name}")
        check(terms(typed)[0] == terms(before)[0], f"typing left {name}")
        return terms(before)

    updates = maintenance("updates", 184)
    installed = maintenance("installed", 222)
    check(updates[0] != title and installed[0] != title and updates[0] != installed[0],
          "expected separate Updates and Installed headings")
    check(updates[1] != body and installed[1] != body, "terms still cover maintenance")
    check(terms(page("discover", 147)) == terms(initial), "terms did not return")
    mouse((770, 662), "left-down", "left-up")
    guest.wait(rb"lxe exit: tid=" + first + rb" parent=\d+ code=0 ", 10)
    check(launch(guest, False) != first, "expected a new Store process")
    check(terms(page("reopened")) == [title, body, buttons], "terms changed after decline")
    log = guest.log.read_bytes()[offset:]
    check(not re.search(rb"spawn: '/System/bin/(?:wxe|lxe|mxe)'", log),
          "unexpected Windows, Linux or macOS runtime launch")
    # AXE also reads the cached catalog on launch and starts background
    # workers at login. Look for package installation and publication.
    check(not re.search(rb"AXE-PROGRESS [0-9]+ Installing|AXE_FINDER_PUBLISHED ", log),
          "unexpected Android package installation")
    print("PASS maintenance remains accessible and declining asks again on restart")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, online=False, qmp=qmp, standard_user=True) as guest:
            with pointer(guest, qmp) as mouse:
                exercise(guest, mouse)
