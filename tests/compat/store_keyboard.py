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


def launch(guest, first):
    guest.key("alt-r")
    guest.wait(rb"size=580x64")
    time.sleep(.4)
    guest.enter("app store")
    if first:
        guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
        guest.allow()
    window = rb"first_present tid=(\d+) win=\d+ size=964x\d+"
    tid = re.search(window, guest.wait(window))[1]
    time.sleep(2)

    return tid


def check_settings(guest, capture, tid, results):
    # Compare only the online action and local result, excluding focus in
    # the sidebar and the title bar of each new Store process.
    action = (278, 66, 399, 90)
    row = (215, 101, 565, 168)
    enabled = results.crop(action)
    check(enabled.convert("L").getextrema()[1] > 120, "missing online search button")
    capture("settings", "ctrl-f", "tab", "ret")
    disabled = capture("disabled", "tab", "spc", "esc")
    check(disabled.crop(action).convert("L").getextrema()[1] < 80, "online action still visible")
    check(disabled.crop(row) == results.crop(row), "local result changed when opting out")

    guest.key("alt-f4")
    time.sleep(2)
    check(launch(guest, False) != tid, "expected a new Store process")
    guest.key("ctrl-f")
    time.sleep(.4)
    guest.text("putty")
    time.sleep(1)
    reopened = capture("reopened")
    check(reopened.crop(action) == disabled.crop(action), "online search setting was lost")
    check(reopened.crop(row) == results.crop(row), "local result missing after restart")
    capture("settings-off", "ctrl-f", "tab", "ret")
    restored = capture("restored", "tab", "spc", "esc")
    check(restored.crop(action) == enabled, "online search did not return")
    print("PASS local result and search opt-out survived Store restart")


def exercise(guest):
    tid = launch(guest, True)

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
    check_settings(guest, capture, tid, results)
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
