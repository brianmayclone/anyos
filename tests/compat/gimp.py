#!/usr/bin/env python3
"""Install Debian GIMP from an empty LXE root, paint, undo and restart offline."""
import re
import tempfile
import time

from PIL import Image, ImageChops

from linux_gui import RED, LIGHT, boot, parser, stage
from qmp_mouse import pointer
from run import check


def exercise(guest, qmp, install):
    guest.enter("lxe gimp /opt/red.ppm")
    path = guest.log.with_suffix(".ppm")
    deadline = time.monotonic() + (900 if install else 120)
    try:
        while time.monotonic() < deadline:
            guest.send(f'screendump "{path}"')
            if path.read_bytes().count(RED) > 50000:
                break
            with guest.log.open("rb") as log:
                log.seek(guest.offset)
                check(b"[ERROR]" not in log.read(), f"GIMP launch failed, see {guest.log}")
            time.sleep(1)
        else:
            guest.screenshot("failed")
            raise TimeoutError("GIMP did not display the test image")
    finally:
        path.unlink(missing_ok=True)

    def canvas(name):
        time.sleep(2)
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as screen:
            # Exclude toolbars, rulers and the animated layer boundary.
            return screen.crop((300, 350, 693, 550)).convert("RGB")

    with pointer(guest, qmp, .28) as mouse:
        initial = canvas("image")
        colors = {color for _, color in initial.getcolors(65536) or []}
        check(colors == {tuple(RED), tuple(LIGHT)}, "GIMP canvas differs from input")
        guest.key("p")
        time.sleep(1)
        mouse((368, 400), "down", (420, 455), (500, 450), (550, 410), (600, 390), "up", (770, 500))
        stroke = canvas("stroke")
        bounds = ImageChops.difference(initial, stroke).getbbox()
        check(bounds and bounds[2] - bounds[0] > 200 and stroke.convert("L").histogram()[0] > 300,
              "no continuous dark brush stroke")
        guest.key("ctrl-y")  # German keyboard layout
        check(canvas("undo") == initial, "undo failed to restore the original pixels")
        guest.key("ctrl-q")
        log = guest.wait(guest.done, 30)
        launcher = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
        check(launcher and re.search(rb"lxe exit: tid=\d+ parent=" + launcher[1] + rb" code=0 ", log),
              "GIMP did not exit cleanly")
        if not install:
            check(b"preparing Debian" not in log, "unexpected reinstallation")
    print("PASS GIMP open, brush, pixel-exact undo, exit 0", flush=True)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args)
    with tempfile.TemporaryDirectory() as work:
        if not args.image:
            qmp = work + "/install"
            with boot(args, disk, install=True, qmp=qmp) as guest:
                exercise(guest, qmp, True)
        qmp = work + "/offline"
        with boot(args, disk, qmp=qmp) as guest:
            out = guest.command("lxe gimp --version")
            check(b"GNU Image Manipulation Program version 2.10" in out, "unexpected GIMP version")
            exercise(guest, qmp, False)


if __name__ == "__main__":
    main()
