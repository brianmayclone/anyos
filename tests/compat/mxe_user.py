#!/usr/bin/env python3
"""Installs a macOS application the way a user does: opens its disk image in
Finder, installs it, starts it, quits, starts it again by its name from the
overview of applications and quits. Without --host and --command the guest uses
what its image contains. The pictures of each step are in --output."""
import os
from pathlib import Path
import re
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/as a user")
from common_base import DISK, ROOT, overlay
from PIL import Image, ImageChops

from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check

FOLDER = "/check"
# The middle of the screen, 1024x768.
FIRST_ICON, INSTALL, APPROVE, OPEN, ALLOW = (383, 224), (690, 554), (620, 505), (690, 554), (640, 610)
OVERVIEW = (332, 725)
PERMISSION = rb"first_present tid=\d+ win=\d+ size=400x494"
FAILED = rb"MXE_LAUNCH_FAILED"
WINDOW = rb"first_present tid=(\d+) win=\d+ size=(\d+)x(\d+)"


def same(folder, first, second):
    """Whether two pictures show the same windows. The menu bar and the dock may differ."""
    a, b = (Image.open(folder / f"verify-{name}.png").convert("RGB") for name in (first, second))
    if a.size != b.size:
        return False
    inner = (0, 27, a.width, a.height - 80)
    changed = ImageChops.difference(a.crop(inner), b.crop(inner)).convert("L").point(lambda v: 255 * (v > 6))
    return changed.histogram()[255] < a.width * a.height * .01


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--host", type=Path, help="mxe-host executable")
    cli.add_argument("--command", type=Path, help="mxe command of anyOS")
    cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
    cli.add_argument("--root", type=Path, help="libraries built by system/mxe/libraries.py")
    cli.add_argument("--root-arm64", type=Path, help="the same for ARM64")
    cli.add_argument("--dmg", type=Path, required=True, help="disk image with one application")
    cli.add_argument("--name", required=True, help="name of the application")
    cli.add_argument("--first", type=float, default=30, help="seconds until the first picture of the application")
    cli.add_argument("--answer", type=int, nargs=2, metavar=("X", "Y"), help="where to click if the program asks a question before it ends")
    cli.add_argument("--escape", action="store_true", help="press Esc each time before the program is told to quit, for those that start with a dialog")
    cli.add_argument("--cpus", type=int, default=4)
    cli.add_argument("--online", action="store_true")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    parts = ((args.host, "/System/mxe/bin/mxe-host"), (args.command, "/System/bin/mxe"), (args.anyui, "/Libraries/libanyui.so"), (args.dmg, f"{FOLDER}/{args.name}{args.dmg.suffix}"))
    libraries = [(p.resolve(), f"/System/mxe/{name}/{p.relative_to(root)}") for root, name in ((args.root, "root"), (args.root_arm64, "root-arm64")) if root
                 for p in sorted(root.rglob("*")) if p.is_file()]
    overlay(base, disk, [(path.resolve(strict=True), target) for path, target in parts if path] + libraries)
    if args.kernel:
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    failures = []
    socket = str(args.output / "q")

    def report(good, what):
        print("PASS" if good else "FAIL", args.name, what, flush=True)
        if not good:
            failures.append(what)

    with boot(args, disk, fresh=True, qmp=socket, cpus=args.cpus, online=args.online, standard_user=True) as guest:
        guest.open_terminal()
        guest.enter(f"/applications/finder.app/finder {FOLDER}")
        guest.wait(rb"first_present tid=.*size=884x552", 45)
        time.sleep(2)

        with pointer(guest, socket) as mouse:
            def click(place, count=1):
                mouse(place, *(["left-down", "left-up"] * count))
                time.sleep(.8)

            def runs(what, seconds):
                """Waits for a window of the program. Returns its process."""
                before = guest.log.stat().st_size
                try:
                    end = time.monotonic() + 150
                    while time.monotonic() < end:
                        found = re.findall(WINDOW, guest.wait(WINDOW, max(1, end - time.monotonic())))[-1]
                        # Small ones are questions and hints of the system.
                        if int(found[1]) >= 200 and int(found[2]) >= 120:
                            break
                    time.sleep(seconds)
                    guest.screenshot(what)
                    text = guest.log.read_bytes()[before:]
                    # The message about a program that failed is a window as well.
                    if re.search(FAILED, text):
                        report(False, f"{what}: it stopped with an error")
                        return None
                    # The overview of the programs may have opened its window in between.
                    # And that of the program may have been there before the first look at the log.
                    process = int(([w for w in re.findall(WINDOW, text) if int(w[1]) >= 200 and int(w[2]) >= 120] or [found])[-1][0])
                    if re.search(rb"exit: tid=%d " % process, text):
                        report(False, f"{what}: it ended by itself")
                        return None
                    if same(args.output, "before", what):
                        report(False, f"{what}: its windows are gone")
                        return None
                    report(True, what)
                    return process
                except TimeoutError:
                    guest.screenshot(what)
                    report(False, f"{what}: no window")

            def quits(process, what):
                """Whether the program has ended."""
                if process is None:
                    return False
                # The first one may only close a question or an assistant, as on a Mac.
                for times in range(1, 4):
                    if args.escape:
                        guest.key("esc")
                        time.sleep(2)
                    guest.key("ctrl-q")
                    if args.answer:
                        time.sleep(4)
                        guest.screenshot(f"{what} question")
                        click(tuple(args.answer))
                    try:
                        guest.wait(rb"exit: tid=%d " % process, 12)
                        report(True, what if times == 1 else f"{what}, told {times} times")
                        return True
                    except TimeoutError:
                        guest.screenshot(f"{what} {times}")
                report(False, f"{what}: still there")
                return False

            click(FIRST_ICON)
            time.sleep(.7)
            guest.screenshot("before")
            click(FIRST_ICON, 2)
            guest.wait(rb"MXE_IMAGE_CONFIRM", 240)
            time.sleep(.6)
            guest.screenshot("confirm")
            click(INSTALL)
            time.sleep(2)
            guest.screenshot("approval")
            click(APPROVE)
            guest.wait(rb"MXE_IMAGE_SAVED", 400)
            time.sleep(.6)
            guest.screenshot("installed")
            report(True, "installed")
            click(OPEN)
            # Asked by the desktop. Later windows belong to the program.
            guest.wait(PERMISSION, 60)
            time.sleep(2)
            guest.screenshot("permission")
            click(ALLOW)
            # Text and Return of the second start must not reach a program that is still open:
            # they could answer its questions.
            check(quits(runs("first start", args.first), "first quit"), "the program did not end, so it was not started again")

            click(OVERVIEW)
            time.sleep(3)
            guest.text(args.name)
            time.sleep(2)
            guest.screenshot("overview")
            guest.key("ret")
            quits(runs("second start", args.first), "second quit")
            guest.screenshot("end")
    check(not failures, f"failed: {', '.join(failures)}")


if __name__ == "__main__":
    main()
