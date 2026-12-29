#!/usr/bin/env python3
"""Play Orbit, the Android game of anyOS, on a disposable 1024x768 desktop.

It passes only with the Android system files in the image: Orbit is an
ordinary app. The disk is never changed.
"""
import os
from pathlib import Path
import re
import tempfile
import time

from PIL import Image

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "AXE/Orbit")
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check

PLANET, MARK, CLOSE = (255, 170, 50), (210, 255, 129), (315, 51)
SCALE = 420 / 256
# Start and end of the field on the desktop, the distance of the edges and the speed in the units of the game
FIELD = (302, 722, 23, 23, 60), (65, 694, 36, 19, 30)


def picture(guest, name):
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"verify-{name}.png")) as image:
        check(image.size == (1024, 768), "requires the standard test desktop")
        return image.convert("RGB")


def spots(image, color):
    return [(x, y) for y in range(40, 700, 2) for x in range(0, 1024, 2) if image.getpixel((x, y)) == color]


def planet(image):
    points = spots(image, PLANET)
    check(len(points) > 40, "no planet in the window")
    return tuple(sum(axis) // len(axis) for axis in zip(*points))


def watch(guest, name):
    """Where the planet is, and when that was: a picture waits a moment first."""
    now = time.monotonic() + .7
    return planet(picture(guest, name)), now


def bounce(at, speed, low, high, seconds):
    """Follow the planet along one axis, as bin/axe/orbit/orbit.c moves it."""
    while seconds > 0:
        step = min(seconds, .01)
        seconds -= step
        at += speed * step
        if at < low and speed < 0 or at > high and speed > 0:
            speed = -speed
    return at, speed


def ahead(old, new):
    """Where the planet will be at a click now. Two pictures tell its direction, the game its speed and edges."""
    (start, then), (end, now) = old, new
    place = []
    for axis, (left, right, before, behind, speed) in enumerate(FIELD):
        left, right, speed = left + before * SCALE, right - behind * SCALE, speed * SCALE
        ways = [bounce(start[axis], way, left, right, now - then) for way in (speed, -speed)]
        way = min(ways, key=lambda way: abs(way[0] - end[axis]))[1]
        place.append(round(bounce(end[axis], way, left, right, time.monotonic() + .05 - now)[0]))
    return tuple(place)


def check_restore(guest, mouse, dock_x, score):
    """Check the first score bar and planet on the standard desktop."""
    bar = (323, 80, 356, 90)
    expected = score.crop(bar)
    check(expected.getcolors(1) == [(expected.width * expected.height, MARK)], "first score bar is not lit")
    mouse((336, 51), "left-down", "left-up")
    time.sleep(3)
    hidden = picture(guest, "hidden")
    check(hidden.crop(bar) != expected and len(spots(hidden, PLANET)) < 40,
          "Orbit is still visible after minimizing")
    mouse((dock_x, 726), "left-down", "left-up")
    time.sleep(3)
    restored = picture(guest, "restored")
    time.sleep(1)
    later = picture(guest, "later")
    check(restored.crop(bar) == later.crop(bar) == expected, "score lost after Dock restore")
    start, end = planet(restored), planet(later)
    check(start != end, "planet stopped after Dock restore")
    print("PASS Dock restore, score and motion", start, end)


def play(guest, socket, *, dock_x=None):
    guest.enter("axe play")
    # The first start waits until the system files are unpacked.
    log = guest.wait(rb"AXE_WINDOW_READY", 240)
    check(b"AXE_PREPARED" in log, "Android does not use the code that was translated in advance")
    time.sleep(2)
    first = watch(guest, "first")
    with pointer(guest, socket, delay=.025) as mouse:
        old = first
        for _ in range(12):
            new = watch(guest, "moving")
            # A busy computer needs longer for a picture than the planet stays in place.
            mouse(ahead(old, new), "left-down", "left-up")
            old = new
            score = picture(guest, "score")
            if spots(score, MARK):
                break
        else:
            raise RuntimeError("no mark after twelve tries to hit the planet")
        check(first[0] != new[0], "the planet does not move")
        if dock_x is not None:
            check_restore(guest, mouse, dock_x, score)
        guest.screenshot("before-close")
        mouse(CLOSE, "left-down", "left-up")
        log = guest.wait(rb"AXE_WINDOW_CLOSED \d+", 30)
    check(re.search(rb"AXE_WINDOW_CLOSED 0", log), "Orbit ended with an error")
    print("PASS Orbit starts, moves, counts a hit and closes")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--dock-x", type=int, help="also restore Orbit from its Dock icon at this x coordinate")
    cli.add_argument("--measure-start", action="store_true", help="time the launcher through its first frame")
    args = cli.parse_args()
    timings = [] if args.measure_start else None
    if args.dock_x is not None and not 0 <= args.dock_x < 1024:
        cli.error("--dock-x must be between 0 and 1023")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "q")
        with boot(args, args.image or args.build / "anyos-uefi.img", fresh=True, qmp=socket, cpus=2,
                  serial_timings=timings) as guest:
            offset = guest.log.stat().st_size
            play(guest, socket, dock_x=args.dock_x)
    if timings is not None:
        from axe_start import startup_ns
        log = guest.log.read_bytes()
        elapsed = startup_ns(log, timings, offset=offset)
        print(f"AXE_START_NS {elapsed}")
