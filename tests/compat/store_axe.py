#!/usr/bin/env python3
"""Exercise the Android Store as UID 1000 on a disposable AXE image.

Requires the stock English 1024x768 desktop, an unconfigured test user, the
AXE runtime with the F-Droid Aegis profile, Internet and a fresh Store cache.
The APK and catalog are fetched by the guest. The disk is never committed.
"""
from pathlib import Path
import os
import subprocess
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


def reinstall_offline(args, disk, socket):
    with boot(args, disk, qmp=socket, standard_user=True) as guest:
        guest.open_terminal()
        logs = guest.command("axe install com.beemdevelopment.aegis", 90)
        check(b"AXE_CACHE_HIT com.beemdevelopment.aegis" in logs
              and b"Receiving package data" not in logs, "no offline cache hit")
        guest.enter("axe open com.beemdevelopment.aegis")
        logs = guest.wait(rb"AXE_WINDOW_SENT", 90)
        check(b"AXE_EMPTY_VAULT_OK" in logs, "expected a clean Aegis session")
        time.sleep(2)
        guest.screenshot("cached")
        with pointer(guest, socket) as mouse:
            mouse((346, 40), "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_CLOSED", 25)
        print("PASS offline Aegis cache after cold boot")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--offline-reinstall", action="store_true",
                     help="remove Aegis, reboot without external networking and reinstall from cache")
    args = cli.parse_args()
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "qmp")
        disk = args.image.resolve(strict=True)
        if args.offline_reinstall:
            with disk.open("rb") as stream:
                fmt = "qcow2" if stream.read(4) == b"QFI\xfb" else "raw"
            overlay = Path(work) / "offline.qcow2"
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", fmt,
                            "-b", disk, overlay], check=True)
            disk = overlay
        with boot(args, disk, install=args.offline_reinstall, fresh=True, qmp=socket,
                  online=True, standard_user=True) as guest:
            exercise(guest, socket)
            if args.offline_reinstall:
                check(b"AXE_CACHE_STORED com.beemdevelopment.aegis" in guest.log.read_bytes(),
                      "verified Aegis package was not cached")
                time.sleep(3)
        if args.offline_reinstall:
            reinstall_offline(args, disk, str(Path(work) / "offline-qmp"))
