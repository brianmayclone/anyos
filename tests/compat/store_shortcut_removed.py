#!/usr/bin/env python3
"""Check Store details after external removal of the Windows test shortcut.

Use a fresh English 1024x768 guest with Probe.app as in windows_store.md.
Requires Pillow. Only the guest snapshot's fixture metadata is renamed.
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


def verify(images, log, other):
    moved = re.search(rb"spawn: '/System/bin/mv' -> T(\d+) ", log)
    check(moved and re.search(rb"exit: tid=" + moved[1] + rb" parent=\d+ code=0 ", log),
          "fixture was not renamed")
    header = (243, 88, 920, 258)
    detail = images["detail"].crop(header)
    listing = images["list"].crop(header)
    check(detail != listing, "expected a distinct detail page")
    expected = detail if other else listing
    check(images["returned"].crop(header) == expected, "wrong page on return to Store")
    for box, label in [((245, 132, 325, 163), "count"), ((305, 185, 470, 214), "first row")]:
        check(images["installed"].crop(box) != images["list"].crop(box), f"{label} unchanged")


def exercise(guest, mouse, other):
    images = {}

    def page(name, click=None):
        if click:
            mouse(click, "left-down", "left-up")
        mouse((950, 725))
        time.sleep(.8)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            images[name] = image.convert("RGB")

    launch(guest, True)
    page("installed", (110, 222))
    # The fixture sorts before About anyOS. Click the title, not Open.
    page("detail", (715 if other else 340, 210))
    guest.open_terminal()
    offset = guest.log.stat().st_size
    guest.enter("sudo mv /Applications/Probe.app/Info.conf /Applications/Probe.app/old")
    time.sleep(1)
    guest.key("ret")
    time.sleep(2)
    page("moved")
    guest.key("alt-f4")
    time.sleep(3)
    page("returned")
    page("list", (110, 222))
    verify(images, guest.log.read_bytes()[offset:], other)
    print("PASS external shortcut removal:", "other details retained" if other else "stale details closed")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--other", action="store_true", help="keep another app's details open")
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
                exercise(guest, mouse, args.other)
