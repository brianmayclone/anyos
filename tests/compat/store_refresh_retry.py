"""Check Store refresh recovery on a clean English 1024x768 guest.

Use --nvme --base build/common-base/clean --output build/store-refresh-retry.
Requires live network access and a system supporting refresh by normal users.
No package installation or agreement is required.
"""
import re
import time

from PIL import Image

from run import check
from store_keyboard import launch
from store_offline_refresh import DISCONNECTED, FAILED, message
from store_versions import run_guest


def exercise(guest, mouse):
    def page(label, x, y):
        mouse((x, y), "left-down", "left-up", (950, 725))
        time.sleep(1)
        return capture(label)

    def capture(label):
        guest.screenshot(label)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{label}.png")) as image:
            return image.convert("RGB")

    store = launch(guest, True)
    heading = (246, 85, 380, 125)
    expected_heading = page("initial-updates", 110, 184).crop(heading)
    page("installed", 110, 222)
    initial = page("detail", 340, 210)
    title = (360, 115, 565, 160)
    status = (244, 647, 670, 674)
    check(initial.crop(title).convert("L").getextrema()[1] > 125, "missing detail title")
    for label, link, expected in [("offline", "off", b"1"), ("retry", "on", b"0")]:
        guest.send("set_link n0 " + link)
        # Allow network recovery and expiry of the failed lookup.
        time.sleep(11 if link == "on" else 3)
        start = guest.log.stat().st_size
        page(label + "-start", 95, 659)
        spawn = rb"spawn: '/System/bin/apkg' -> T(\d+) "
        guest.wait(spawn, 15)
        child = re.search(spawn, guest.log.read_bytes()[start:])
        check(child is not None, f"{label} did not launch apkg")
        exit_line = rb"exit: tid=" + child[1] + rb" parent=" + store + rb" code=(-?\d+) "
        code = re.search(exit_line, guest.wait(exit_line, 75))[1]
        check(code == expected, f"{label} apkg exit {code!r}")
        time.sleep(2)
        frame = capture(label)
        check(frame.crop(title) == initial.crop(title), f"{label} changed selected app")
        bar = frame.crop(status)
        if link == "off":
            red = sum(r > 170 and g < 100 for r, g, _ in
                      (bar.getpixel((x, y)) for x in range(24) for y in range(27)))
            check(red > 5, "offline error mark missing")
        else:
            check(bar == initial.crop(status), "retry did not clear the error")
    page("back", 278, 94)
    updates = page("updates", 110, 184)
    check(updates.crop(heading) == expected_heading, "Updates did not reopen")
    check(message(updates) not in (FAILED, DISCONNECTED), "stale failure in Updates list")
    check(updates.crop(status) == initial.crop(status), "error returned on Updates")
    print("PASS offline failure cleared on successful retry with detail open")


if __name__ == "__main__":
    run_guest(__doc__, lambda work: [], exercise, online=True)
