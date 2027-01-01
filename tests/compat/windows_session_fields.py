#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""#1955, offline on the stock 1024x768 desktop. Use the official 0.85 w64/putty.exe."""
import hashlib
from pathlib import Path
import re
import subprocess
import tempfile
import time

from PIL import Image, ImageChops
from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check

SHA256 = "d01fdb5aae8f112526040a39b0bfb9e27d813003178645e65f8d1cfdb2a26c87"
FIELDS = {"host": (437, 247, 685, 264), "session": (437, 381, 685, 398)}
PANEL = (424, 203, 790, 558)


def changes(a, b, rect):
    diff = ImageChops.difference(a.crop(rect), b.crop(rect))
    red, green, blue = diff.split()
    brightest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return sum(brightest.histogram()[41:])


def verify(folder):
    def image(name):
        with Image.open(folder / f"verify-{name}.png") as frame:
            check(frame.size == (1024, 768), "expected the stock desktop")
            return frame.convert("RGB")

    empty, typed, keyboard, back = map(image, ("empty", "typed", "keyboard", "back"))
    check(changes(typed, keyboard, PANEL) > 4000, "no category change")
    check(changes(back, keyboard, PANEL) > 4000, "no return to Session")
    for name, rect in FIELDS.items():
        check(changes(empty, typed, rect) > 80, f"{name} was not edited")
        check(typed.crop(rect).tobytes() == back.crop(rect).tobytes(), f"{name} changed on return")
        print("PASS unchanged", name)


def exercise(guest, mouse):
    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(.4)

    def session(name):
        # Keep the caret outside the two fields being compared.
        click(735, 255)
        mouse((900, 110))
        guest.screenshot(name)

    guest.enter("wxe run /check/putty.exe")
    spawn = rb"wxe spawn: '/check/putty\.exe' -> T(\d+) \(pe32\+,"
    tid = re.search(spawn, guest.wait(spawn, 40))[1]
    guest.wait(rb"first_present tid=\d+ win=\d+ size=600x504\b", 30)
    time.sleep(3)
    session("empty")
    for y, text in ((255, "example.invalid"), (389, "localtest")):
        click(489, y)
        guest.text(text)
        time.sleep(.5)
    session("typed")
    click(274, 249)
    guest.screenshot("keyboard")
    click(252, 181)
    session("back")
    guest.key("alt-f4")
    guest.wait(rb"wxe run: process " + tid + rb" exited with 0\b", 30)


def main():
    cli = parser()
    cli.add_argument("--putty", required=True, type=Path)
    args = cli.parse_args()
    app = args.putty.resolve(strict=True)
    check(hashlib.sha256(app.read_bytes()).hexdigest() == SHA256, "expected PuTTY 0.85 x64")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        folder = Path(tmp)
        probe = folder / "fields.exe"
        subprocess.run(["bash", Path(__file__).with_name("build-pe-session-fields.sh"), probe], check=True)
        disk = folder / "test.qcow2"
        overlay((ROOT / "clean").resolve(strict=True), disk,
                [(app, "/check/putty.exe"), (probe, "/check/fields.exe")])
        qmp = str(folder / "qmp")
        with boot(args, disk, fresh=True, online=False, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            guest.command("wxe setup", expected_status=0)
            guest.enter("wxe run /check/fields.exe")
            spawn = rb"wxe spawn: '/check/fields\.exe' -> T(\d+) \(pe32\+,"
            tid = re.search(spawn, guest.wait(spawn, 30))[1]
            done = rb"wxe run: process " + tid + rb" exited with (\d+)\b"
            out = guest.wait(rb"SESSION ready|" + done, 30)
            if b"SESSION ready" in out:
                time.sleep(.7)
                guest.text("sample")
                out = guest.wait(done, 45)
            status = int(re.search(done, out)[1])
            print("Win64 field notifications and selection", int(tid), "exit", status)
            time.sleep(.8)
            exercise(guest, mouse)
    verify(args.output)
    check(status == 0, f"field control failed with {status}")


if __name__ == "__main__":
    main()
