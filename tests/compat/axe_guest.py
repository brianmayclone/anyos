#!/usr/bin/env python3
"""Exercise the native AXE sample on a disposable anyOS desktop (1024x768)."""
from pathlib import Path
import re
import tempfile
import time

from PIL import Image

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def picture(guest, name):
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"verify-{name}.png")) as image:
        check(image.size == (1024, 768), "requires the standard test desktop")
        return image.convert("RGB")


def planet(image):
    points = [(x, y) for y in range(268, 565, 3) for x in range(260, 765, 3)
              if image.getpixel((x, y)) == (255, 170, 50)]
    check(len(points) > 40, "no rendered planet in the activity window")
    return tuple(sum(axis) // len(axis) for axis in zip(*points))


def exercise(guest, socket, bootstrap):
    if bootstrap:
        output = guest.command("axe run bootstrap", 45)
        check(b"AXE_BOOTSTRAP_OK" in output, "Android ELF and environment check failed")
    guest.enter("axe play")
    started = guest.wait(rb"spawn: '/System/axe/system/bin/activity' -> T[0-9]+ ", 30)
    tid = re.search(rb"spawn: '/System/axe/system/bin/activity' -> T([0-9]+) ", started)[1]
    time.sleep(1)
    first = planet(picture(guest, "first"))
    with pointer(guest, socket, delay=.025) as mouse:
        for attempt in range(4):
            position = planet(picture(guest, "moving"))
            if attempt == 0:
                check(first != position, "activity did not advance")
            mouse(position, "left-down", "left-up")
            scored = picture(guest, "score")
            if scored.getpixel((300, 272)) == (210, 255, 129):
                break
        else:
            raise RuntimeError("no score change after pointer input")
        mouse((208, 382), "left-down", "left-up")
        picture(guest, "background")
        mouse((662, 725), "left-down", "left-up")
        restored = picture(guest, "restored")
        check(restored.getpixel((300, 272)) == (210, 255, 129), "score lost after Dock restore")
        check(planet(restored) != planet(picture(guest, "resumed")), "game did not resume")
        mouse((270, 236), "left-down", "left-up")
        guest.wait(rb"exit: tid=" + tid + rb" parent=\d+ code=0 ", 10)
        guest.wait(guest.done, 10)
    print("PASS AXE activity, animation, input, Dock restore, lifecycle and clean exit")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--bootstrap", action="store_true", help="also run the installed bootstrap probe")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "q")
        with boot(args, args.image or args.build / "anyos-uefi.img", fresh=True, qmp=qmp, cpus=2) as vm:
            exercise(vm, qmp, args.bootstrap)
