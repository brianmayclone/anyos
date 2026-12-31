#!/usr/bin/env python3
"""Check an informational Microsoft Store entry in a clean English 1024x768 guest."""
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
    start = guest.log.stat().st_size

    def click(x, y):
        mouse((x, y), "left-down", "left-up", (940, 640))
        time.sleep(.8)

    def capture(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            return image.convert("L")

    def label(image, box, width, text):
        ink = image.crop(box).point(lambda n: 255 if n > 100 else 0).getbbox()
        check(ink and abs(ink[2] - ink[0] - width) <= 4, f"unexpected {text} label")

    guest.key("ctrl-f")
    time.sleep(.4)
    guest.text("windows calculator")
    time.sleep(1)
    click(355, 150)
    result = wait_status(guest, "result", "included")
    title = (300, 183, 500, 206)
    label(result, title, 138, "Windows Calculator")
    check(result.crop((500, 184, 605, 222)).getextrema()[1] < 45, "unexpected row action")
    label(result, (300, 207, 500, 227), 101, "Not supported yet")
    click(350, 211)
    details = capture("details")
    label(details, (350, 115, 710, 150), 264, "Windows Calculator")
    label(details, (820, 145, 970, 185), 105, "Not supported yet")
    label(details, (820, 375, 970, 405), 93, "Microsoft Store")
    guest.key("alt-left")
    time.sleep(.6)
    click(780, 107)
    hidden = capture("hidden")
    label(hidden, (242, 175, 500, 203), 122, "No matching apps")
    click(780, 107)
    restored = capture("restored")
    row = (300, 183, 600, 227)
    check(restored.crop(row) == result.crop(row), "listing changed after showing it again")
    log = guest.log.read_bytes()[start:]
    check(not re.search(rb"first_present tid=" + tid + rb" win=\d+ size=580x438", log),
          "unexpected installer review")
    check(b".msstore/stage-" not in log and b"wxe spawn:" not in log, "unexpected setup")
    print("PASS Windows Calculator listing, details and unsupported filter")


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
