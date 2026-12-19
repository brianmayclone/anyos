#!/usr/bin/env python3
"""Exercise the Unciv 5.0.6 Store profile on a clean English 1024x768 desktop.

The standard user downloads the release from the live F-Droid repository.
Review the language, main menu and map screenshots for visual correctness.
"""
from pathlib import Path
import os
import tempfile
import time

os.environ.update(ANYOS_VM_PREVIEW="1", ANYOS_VM_PREVIEW_LABEL="AXE/Aegis")
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, socket):
    with pointer(guest, socket) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up", (804, 410))
            time.sleep(.6)

        guest.key("alt-r")
        guest.wait(rb"first_present tid=.*size=580x64")
        time.sleep(.4)
        guest.enter("app store")
        guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
        time.sleep(1)
        guest.key("ret")
        guest.wait(rb"first_present tid=.*size=964x644")
        time.sleep(2)
        click(100, 242)
        guest.wait(rb"AXE catalog: [1-9][0-9]* authenticated F-Droid packages", 180)
        time.sleep(2)
        guest.screenshot("catalog")
        click(120, 84)
        for key in "unciv":
            guest.key(key)
        time.sleep(1)
        click(552, 190)
        guest.screenshot("detail")
        click(310, 465)
        guest.wait(rb"AXE-PROGRESS [0-9]+ Receiving package data", 90)
        guest.screenshot("install")
        guest.wait(rb"AXE-PROGRESS [0-9]+ Checking Android signer", 90)
        guest.wait(rb"AXE catalog: [1-9][0-9]* authenticated F-Droid packages", 90)
        time.sleep(2)
        guest.screenshot("installed")
        click(552, 190)
        logs = guest.wait(rb"AXE_EGL_SWAP", 120)
        check(b"AXE_PACKAGE_VERIFIED" in logs and b"AXE_EGL_CONTEXT" in logs,
              "APK and software renderer must initialize")
        time.sleep(10)
        guest.screenshot("language")

        def frame():
            path = guest.log.with_name("unciv.ppm")
            try:
                guest.send(f'screendump "{path}"')
                header, _, data = path.read_bytes().partition(b"\n255\n")
                check(header == b"P6\n1024 768" and len(data) == 1024 * 768 * 3,
                      "expected stock English desktop geometry")
                return b"".join(data[(1024*y+332)*3:(1024*y+692)*3] for y in range(54, 694))
            finally:
                path.unlink(missing_ok=True)

        def changed(before, threshold, timeout):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                after = frame()
                if sum(abs(a-b) > 10 for a,b in zip(before, after)) > threshold:
                    return after
                time.sleep(1)
            raise RuntimeError("Unciv frame did not change after input")

        initial = frame()
        click(512, 574)
        selected = changed(initial, 8000, 15)
        guest.screenshot("swedish")
        click(509, 130)
        english = changed(selected, 8000, 15)
        guest.screenshot("english")
        click(626, 652)
        time.sleep(10)
        menu = changed(english, 60000, 25)
        guest.screenshot("main")
        click(498, 193)
        time.sleep(23)
        changed(menu, 60000, 50)
        guest.screenshot("world")
        click(346, 40)
        guest.wait(rb"AXE_WINDOW_CLOSED", 40)
        print("PASS signed game, GLES frames, input transitions and activity close")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "qmp")
        with boot(args, args.image.resolve(strict=True), fresh=True, qmp=socket,
                  online=True, standard_user=True) as guest:
            exercise(guest, socket)
