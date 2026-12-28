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
from axe_store import CATALOG, CLOSE_APP, FIRST_TITLE, Store
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check

REMOVE = (455, 485)


def exercise(guest, socket):
    with pointer(guest, socket) as mouse:
        store = Store(guest, mouse)
        store.open()
        log = store.install("aegis", "com.beemdevelopment.aegis")
        check(b"Checking the publisher" in log and b"AXE_FINDER_PUBLISHED com.beemdevelopment.aegis" in log,
              "the package must be checked before it is installed")
        store.launch()
        time.sleep(4)
        guest.screenshot("open")
        store.close()
        time.sleep(1)
        store.click(*FIRST_TITLE)
        time.sleep(1)
        guest.screenshot("remove")
        store.click(*REMOVE)
        guest.wait(CATALOG, 90)
        time.sleep(2)
        guest.screenshot("removed")
        print("PASS Store catalog, package check, Aegis window and removal")


def reinstall_offline(args, disk, socket):
    with boot(args, disk, qmp=socket, standard_user=True) as guest:
        guest.open_terminal()
        logs = guest.command("axe install com.beemdevelopment.aegis", 90)
        check(b"AXE_CACHE_HIT com.beemdevelopment.aegis" in logs
              and b"Receiving package data" not in logs, "no offline cache hit")
        guest.enter("axe open com.beemdevelopment.aegis")
        guest.wait(rb"AXE_WINDOW_READY", 90)
        time.sleep(4)
        guest.screenshot("cached")
        with pointer(guest, socket) as mouse:
            mouse(CLOSE_APP, "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_CLOSED 0", 25)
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
