#!/usr/bin/env python3
"""Exercise Get while Store screenshots arrive, with a mouse or --keyboard.

Use a fresh English 1024x768 image with AXE, a cold Store cache and network.
The disposable guest stops after the installer starts checking F-Droid.
"""
from pathlib import Path
import tempfile
import time

from PIL import Image

from axe_store import DETAIL_ACTION, FIRST_TITLE, SEARCH, Store
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, mouse, keyboard):
    store = Store(guest, mouse)
    store.open()
    store.click(*SEARCH)
    guest.text("aegis")
    time.sleep(2)
    mouse(FIRST_TITLE, "left-down", "left-up")
    time.sleep(.35)
    if keyboard:
        guest.key("ctrl-f")
        time.sleep(.2)
        guest.key("shift-tab")
    else:
        mouse(DETAIL_ACTION, "left-down")
    guest.screenshot("held")
    time.sleep(7)
    guest.screenshot("loaded")
    if keyboard:
        guest.key("ret")
    else:
        mouse("left-up")
    time.sleep(2)
    guest.screenshot("released")

    def frame(name):
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    held, loaded = frame("held"), frame("loaded")
    gallery = (243, 308, 674, 640)
    action = (820, 135, 970, 194)
    check(held.crop(gallery) != loaded.crop(gallery), "no gallery change during input, repeat with a cold cache")
    check(held.crop(action) == loaded.crop(action), "Get changed while the gallery loaded")
    guest.wait(rb"AXE-PROGRESS \d+ Checking the signature of F-Droid", 30)
    print("PASS Get after gallery load")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--keyboard", action="store_true", help="focus Get and press Enter after loading")
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "qmp")
        with boot(args, args.image, online=True, fresh=True, standard_user=True, qmp=socket) as guest:
            with pointer(guest, socket) as mouse:
                exercise(guest, mouse, args.keyboard)
