#!/usr/bin/env python3
"""Download the free Microsoft Store PuTTY MSI and decline system authorization.

Requires a disposable English 1024x768 guest with a personal account.
"""
import hashlib
import re
import tempfile
import time
from pathlib import Path

from PIL import Image

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check
from store_catalog_retry import wait_status
from store_keyboard import launch


def exercise(guest, mouse):
    tid = launch(guest, True)
    offset = guest.log.stat().st_size

    def keys(*sequence):
        for key in sequence:
            guest.key(key)
            time.sleep(.35)

    keys("ctrl-f")
    guest.text("putty")
    time.sleep(1)
    keys("ctrl-f", "shift-tab", "shift-tab", "ret")
    wait_status(guest, "online", "included")
    keys("ctrl-f", "shift-tab", "ret")
    keys("ctrl-f", "shift-tab", "ret")
    keys("ctrl-f", "shift-tab", "shift-tab", "ret")
    review_window = rb"first_present tid=" + tid + rb" win=\d+ size=580x438"
    guest.wait(review_window, 8)

    def capture(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    review = capture("review")
    # Pin the visible English review, including the source and terms.
    bounds = (243, 201, 780, 558)
    body = review.crop(bounds)
    check(hashlib.sha256(body.tobytes()).hexdigest() ==
          "655ef0b32fdf33c05dab88538dac42357680b108afd637b51d7dfc55563954a1",
          "unexpected PuTTY 0.85.0.0 review, stopping before download")
    mouse((720, 595), "left-down", "left-up", (970, 655))
    engine = rb"wxe spawn: '[^']+/System32/msiexec\.exe' -> T(\d+) \(pe32\+,"
    child = re.search(engine, guest.wait(engine, 120))[1]
    time.sleep(3)
    mouse((338, 482), "left-down", "left-up", (970, 655))
    time.sleep(.6)
    guest.screenshot("prompt")
    keys("esc")
    cancelled = rb"lxe exit: tid=" + child + rb" parent=(\d+) code=1602 "
    wrapper = re.search(cancelled, guest.wait(cancelled, 20))[1]
    guest.wait(rb"lxe exit: tid=" + wrapper + rb" parent=\d+ code=1602 ", 10)
    time.sleep(2)
    guest.screenshot("cancelled")
    time.sleep(2)
    returned = capture("returned")
    button = (840, 155, 950, 179)
    check(returned.crop(button) == review.crop(button), "Get did not return")
    mouse((896, 167), "left-down", "left-up", (970, 655))
    guest.wait(review_window, 8)
    time.sleep(.6)
    check(capture("retry").crop(bounds) == body, "different PuTTY review after cancellation")
    keys("esc")
    time.sleep(1)
    # Clicking Get changes its focus color. Compare the area the review covered.
    check(capture("dismissed").crop(bounds) == returned.crop(bounds),
          "PuTTY details did not return after Escape")
    log = guest.log.read_bytes()[offset:]
    check(not re.search(rb"first_present tid=" + tid + rb" win=\d+ size=500x\d+", log),
          "unexpected Store alert after cancellation")
    check(log.count(b"wxe spawn:") == 1, "unexpected second Windows process")
    print("PASS x64 MSI cancelled at authorization with status 1602, review reopened and dismissed")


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
        with boot(args, args.image, fresh=True, online=True, qmp=qmp, standard_user=True) as guest:
            with pointer(guest, qmp) as mouse:
                exercise(guest, mouse)
