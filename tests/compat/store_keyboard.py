#!/usr/bin/env python3
"""Open and dismiss the PuTTY WinGet review offline using only the keyboard.

Requires Pillow, a clean 1024x768 English desktop and the bundled catalog.
No installer is approved.
"""
import re
import time

from PIL import Image

from linux_gui import boot, parser
from run import check


def exercise(guest):
    guest.key("alt-r")
    guest.wait(rb"size=580x64")
    time.sleep(.4)
    guest.enter("app store")
    guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
    guest.allow()
    window = rb"first_present tid=(\d+) win=\d+ size=964x\d+"
    tid = re.search(window, guest.wait(window))[1]
    time.sleep(2)

    def capture(name, *keys):
        for key in keys:
            guest.key(key)
            time.sleep(.3)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
            # Exclude the clock, window chrome and Dock.
            return image.crop((32, 75, 986, 688)).convert("RGB")

    guest.key("ctrl-f")
    time.sleep(.4)
    guest.text("putty")
    time.sleep(1)
    results = capture("results")
    focused = capture("result", "shift-tab")
    edge = [focused.getpixel((x - 32, 177 - 75)) for x in range(310, 470)]
    check(sum(b > r + 90 for r, _, b in edge) > 150, "missing result focus")
    linux = capture("linux", "ret")
    windows = capture("windows", "ctrl-f", "shift-tab", "ret")
    check(linux != windows, "edition did not change")
    before = capture("get", "ctrl-f", "shift-tab", "shift-tab")
    review = rb"first_present tid=" + tid + rb" win=\d+ size=580x438"
    check(not re.search(review, guest.log.read_bytes()), "premature review")
    guest.key("ret")
    guest.wait(review, 15)
    capture("review")
    check(capture("dismissed", "esc") == before, "Escape did not restore Get focus")
    back = capture("back", "alt-left")
    content = (200, 0, results.width, results.height)
    check(back.crop(content) == results.crop(content), "result list changed after return")
    check(capture("again", "alt-left") == back, "second Back changed the list")
    log = guest.log.read_bytes()
    check(len(re.findall(review, log)) == 1, "expected exactly one review")
    start = re.search(rb"spawn: '/Applications/App Store.app' -> T" + tid + rb" ", log)
    check(start, "missing Store launch")
    check(not re.search(rb"spawn: '/System/bin/(?:wxe|lxe)'", log[start.end():]),
          "unexpected installer launch")
    print("PASS keyboard navigation, review, Escape and Back")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, args.image, fresh=True, online=False, standard_user=True) as guest:
        exercise(guest)
