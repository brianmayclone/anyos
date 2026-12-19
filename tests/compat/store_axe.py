#!/usr/bin/env python3
"""Exercise the Android Store as UID 1000 on a disposable AXE image.

Requires the stock English 1024x768 desktop, an unconfigured test user, the
AXE runtime with the F-Droid Aegis profile, Internet and a fresh Store cache.
The APK and catalog are fetched by the guest. The disk is never committed.
"""
from pathlib import Path
import tempfile
import time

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
        for key in "aegis":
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
        logs = guest.wait(rb"AXE_WINDOW_SENT", 90)
        check(b"AXE_WINDOW_REPOSITORY_OK" in logs and b"AXE_EMPTY_VAULT_OK" in logs,
              "repository window must start with an empty vault")
        time.sleep(1)
        guest.screenshot("open")
        click(346, 40)
        guest.wait(rb"AXE_WINDOW_CLOSED", 20)
        time.sleep(1)
        click(377, 173)
        click(455, 465)
        guest.wait(rb"AXE catalog: [1-9][0-9]* authenticated F-Droid packages", 90)
        time.sleep(2)
        guest.screenshot("removed")
        print("PASS Store F-Droid catalog, package verification, empty Aegis window and removal")


if __name__ == "__main__":
    cli = parser()
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, qmp=socket, online=True, standard_user=True) as guest:
            exercise(guest, socket)
