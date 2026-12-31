#!/usr/bin/env python3
"""Check offline retry and an oversized live Microsoft Store manifest.

Requires a clean English 1024x768 guest, Pillow and the German catalog.
Sends two explicit search terms. Never opens an installation review.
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


def wait_status(guest, name, expected):
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        time.sleep(1)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            gray = image.convert("L")
        # The Retry button extends past the idle search button. Plain
        # status labels have no button fill and end at different columns.
        button = gray.getpixel((405, 143)) > 45
        ink = gray.crop((320, 141, 600, 162)).point(lambda n: 255 if n > 110 else 0)
        bounds = ink.getbbox()
        if not bounds:
            continue
        right = 320 + bounds[2]
        # The result count shifts the button. Measure its fill above
        # the text, independently of the starting column.
        if expected == "retry" and button and all(
            gray.getpixel((x, 143)) > 45 for x in range(330, 531)
        ):
            return gray
        if expected == "empty" and not button and 507 <= right <= 517:
            return gray
        if expected == "included" and not button and 453 <= right <= 463:
            return gray
    raise TimeoutError(f"expected {expected} in {name}, inspect the saved image")


def exercise(guest, mouse):
    tid = launch(guest, True)
    start = guest.log.stat().st_size

    def query(text):
        guest.key("ctrl-f")
        time.sleep(.4)
        guest.key("ctrl-a")
        guest.text(text)
        time.sleep(1)

    def submit(name, expected):
        mouse((355, 150), "left-down", "left-up", (940, 640))
        return wait_status(guest, name, expected)

    guest.send("set_link n0 off")
    query("pdf24 creator")
    offline = submit("offline", "retry")
    guest.send("set_link n0 on")
    time.sleep(3)
    skipped = submit("skipped", "empty")
    results = (245, 175, 880, 300)
    check(offline.crop(results) == skipped.crop(results), "unexpected PDF24 result")
    query("putty")
    included = submit("included", "included")
    check(included.crop(results) != skipped.crop(results), "missing PuTTY result")
    log = guest.log.read_bytes()[start:]
    check(not re.search(rb"first_present tid=" + tid + rb" win=\d+ size=580x438", log),
          "unexpected installer review")
    check(b".msstore/stage-" not in log and b"wxe spawn:" not in log, "unexpected setup")
    print("PASS offline retry, skipped manifest and subsequent online search")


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
