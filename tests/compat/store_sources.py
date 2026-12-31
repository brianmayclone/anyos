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
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        time.sleep(1)
        # Wait for the English "Microsoft Store included" status.
        label = capture("online").crop((320, 141, 600, 162)).convert("L")
        ink = label.point(lambda n: 255 if n > 110 else 0).getbbox()
        if ink and 133 <= ink[2] <= 143 and label.getpixel((85, 2)) < 45:
            break
    else:
        raise TimeoutError("PuTTY online search did not complete")
    live = source("live", 161)
    keys("ctrl-f", "tab", "ret", "tab", "spc", "esc")
    capture("disabled")
    restored = source("restored", 108)
    product = (243, 201, 780, 282)
    check(local.crop(product) == live.crop(product), "product, publisher or version changed")
    dialog = (243, 201, 780, 558)
    check(local.crop(dialog) == restored.crop(dialog), "WinGet review not restored")
    log = guest.log.read_bytes()[offset:]
    check(len(re.findall(review, log)) == 3, "expected exactly three reviews")
    check(b".msstore/stage-" not in log and b"wxe spawn:" not in log, "unexpected setup")
    print("PASS local, online and restored installer source")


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
