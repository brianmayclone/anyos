#!/usr/bin/env python3
"""The user resizes and maximizes windows of Linux programs.

The program learns the new size and draws it completely. A smaller size than
it allows is refused, and a window of a fixed size stays as it is. A program
can ask twice to be maximized, and gets Escape while it fills the screen.
--replace puts newly built system files into the disposable disk.
"""
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from linux_dialog import Mouse, area
from linux_gui import HERE, boot, check, parser, stage

RED, BLUE = (255, 0, 0), (0, 0, 255)
BORDER = 12


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--replace", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)

    def prepare(root, opt):
        subprocess.run(["cc", "-O2", "-static", HERE / "linux_x11_resize.c", "-lxcb", "-lXau", "-lXdmcp",
                        "-o", opt / "linux_x11_resize"], check=True)
        for host, guest in args.replace:
            target = root / guest.lstrip("/")
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(host, target)

    disk = stage(args, prepare)
    with tempfile.TemporaryDirectory() as work:
        qmp = Path(work) / "qmp"
        with boot(args, disk, install=True, qmp=qmp) as guest:
            mouse = Mouse(qmp)

            def start(option=""):
                guest.enter("lxe gui --user /opt/linux_x11_resize " + option)
                guest.wait(rb"RESIZE-READY", 60)
                time.sleep(2)

            def stop():
                guest.open_terminal()
                guest.enter("killall lxegui")
                guest.wait(rb"lxe gui: application exited", 60)
                time.sleep(3)
                guest.offset = guest.log.stat().st_size

            def window(name):
                """Outer edges, after a check that all of the window is drawn."""
                guest.screenshot(name)
                path = guest.log.with_name(f"{guest.log.stem}-{name}.png")
                red, inner = area(path, RED)
                blue, outer = area(path, BLUE)
                check(inner and outer, f"{name}: the window is missing")
                w, h = outer[2] - outer[0], outer[3] - outer[1]
                full = (w - 2 * BORDER) * (h - 2 * BORDER)
                check(inner[0] - outer[0] == BORDER and red >= full * .99, f"{name}: not drawn completely")
                # The Dock throws its shadow on the lower edge of a full window.
                check(blue >= (w * h - full) * .75, f"{name}: the frame has gaps")
                print(name, outer, flush=True)
                return outer

            def size(box):
                return box[2] - box[0], box[3] - box[1]

            def told(since):
                """The last size that the program was told."""
                found = re.findall(rb"SIZE (\d+) (\d+)", guest.log.read_bytes()[since:])
                check(found, "the program learned no size")
                return tuple(map(int, found[-1])), len(found)

            def drag_corner(box, dx, dy):
                since = guest.log.stat().st_size
                mouse.drag(box[2] + 1, box[3] + 1, dx, dy)
                time.sleep(2)
                return since

            for option, steps in (("", 40), ("1", 6)):  # also a program that is slow to answer
                start(option)
                first = window("start" + option)
                check(size(first) == (400, 300), "wrong size at the start")
                since = drag_corner(first, 120, 90)
                if option:
                    time.sleep(steps + 8)
                larger = window("larger" + option)
                check(abs(size(larger)[0] - 520) <= 3 and abs(size(larger)[1] - 390) <= 3, "not resized to the pointer")
                check(told(since)[0] == size(larger), "the program knows another size")
                check(told(since)[1] <= steps, "too many sizes in between")
                if option:
                    stop()
                    continue
                since = drag_corner(larger, -300, -250)
                least = window("least")
                check(told(since)[0] == size(least) == (320, 240), "smaller than the program allows")

                # The green button, then again
                button = (least[0] + 54, least[1] - 15)
                since = guest.log.stat().st_size
                mouse.drag(*button)
                guest.wait(rb"MAXIMIZED 1", 10)
                time.sleep(2)
                full = window("maximized")
                check(size(full)[0] >= 1000 and size(full)[1] >= 600, "does not fill the desktop")
                check(told(since)[0] == size(full), "the program knows another size when maximized")
                since = guest.log.stat().st_size
                mouse.drag(full[0] + 54, full[1] - 15)
                guest.wait(rb"MAXIMIZED 0", 10)
                time.sleep(2)
                check(window("restored") == least, "not where it was before")
                check(told(since)[0] == (320, 240), "the program knows another size when restored")
                stop()

            start("again")
            twice = window("maximized-twice")
            check(size(twice)[0] >= 1000 and size(twice)[1] >= 600, "does not fill the desktop when it asks twice")
            stop()

            start("full")
            check(size(window("full-screen")) == (1024, 768), "does not fill the screen")
            guest.key("esc")
            guest.wait(rb"KEY 9\b", 10)
            time.sleep(1)
            check(size(window("after-escape")) == (1024, 768), "Escape has ended the full screen")
            guest.key("alt-ret")
            time.sleep(2)
            check(size(window("left-full-screen")) == (400, 300), "Alt+Enter does not leave the full screen")
            stop()

            start("fixed")
            fixed = window("fixed")
            mouse.drag(fixed[2] - 1, fixed[3] - 1, 100, 80)  # beside it is the Terminal
            mouse.drag(fixed[0] + 54, fixed[1] - 15)
            time.sleep(2)
            check(size(window("fixed-after")) == (400, 300), "a window of a fixed size has changed")
    print("PASS windows follow the user")


if __name__ == "__main__":
    main()
