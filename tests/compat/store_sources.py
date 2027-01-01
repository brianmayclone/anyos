#!/usr/bin/env python3
"""Compare PuTTY installer previews before and after a Microsoft Store search.

Uses a clean English 1024x768 guest and Pillow. Sends the search term
"putty" once. Dismisses all reviews without requesting a download.
"""
import re
import time

from PIL import Image

from linux_gui import boot, parser
from run import check
from store_catalog_retry import wait_status
from store_keyboard import launch


def exercise(guest):
    tid = launch(guest, True)
    offset = guest.log.stat().st_size
    review = rb"first_present tid=" + tid + rb" win=\d+ size=580x438"

    def keys(*sequence):
        for key in sequence:
            guest.key(key)
            time.sleep(.35)

    def capture(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("RGB")

    def source(name, right):
        # Open the single result, select Windows, then activate Get.
        keys("ctrl-f", "shift-tab", "ret")
        keys("ctrl-f", "shift-tab", "ret")
        keys("ctrl-f", "shift-tab", "shift-tab", "ret")
        guest.wait(review, 8)
        page = capture(name)
        row = page.crop((250, 282, 560, 300))
        ink = row.convert("L").point(lambda n: 255 if n > 110 else 0).getbbox()
        check(ink and abs(ink[2] - right) <= 5, f"unexpected source in {name}")
        keys("esc", "alt-left")
        return page

    keys("ctrl-f")
    guest.text("putty")
    time.sleep(1)
    local = source("local", 108)
    keys("ctrl-f", "shift-tab", "shift-tab", "ret")
    wait_status(guest, "online", "included")
    live = source("live", 161)
    keys("ctrl-f", "tab", "ret", "tab", "spc", "esc")
    capture("disabled")
    restored = source("restored", 108)
    keys("ctrl-f", "tab", "ret", "tab", "spc", "esc")
    enabled = source("enabled", 108)
    guest.send("set_link n0 off")
    keys("ctrl-f", "shift-tab", "shift-tab", "ret")
    wait_status(guest, "retry", "retry")
    offline = source("offline", 108)
    product = (243, 201, 780, 282)
    check(local.crop(product) == live.crop(product), "product, publisher or version changed")
    dialog = (243, 201, 780, 558)
    check(local.crop(dialog) == restored.crop(dialog), "WinGet review not restored")
    check(local.crop(dialog) == enabled.crop(dialog), "old offer returned on opt-in")
    check(local.crop(dialog) == offline.crop(dialog), "failed search changed local offer")
    log = guest.log.read_bytes()[offset:]
    check(len(re.findall(review, log)) == 5, "expected exactly five reviews")
    check(b".msstore/stage-" not in log and b"wxe spawn:" not in log, "unexpected setup")
    print("PASS local, online and restored installer source after link loss")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, args.image, fresh=True, online=True, standard_user=True) as guest:
        exercise(guest)
