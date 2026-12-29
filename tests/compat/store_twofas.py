#!/usr/bin/env python3
"""Exercise the Android Store as UID 1000 on a disposable AXE image.

Requires the stock English 1024x768 desktop, an unconfigured test user, the
AXE runtime with the pinned 2FAS release, Internet and a fresh Store cache.
The APK and catalog are fetched by the guest. The disk is never committed.
"""
import base64
import os
from pathlib import Path
import subprocess
import tempfile
import time

from PIL import Image

os.environ["ANYOS_VM_PREVIEW"] = "1"
os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Android/2FAS")
from axe_store import CLOSE_APP, FIRST_ACTION, Store
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def token_row(guest, name, top):
    # The account label and six digits are in different positions on
    # the pairing sheet and the restored home screen. Do not retain or
    # print any recognized token value.
    # AXE_WINDOW_READY may still show the loading spinner while Room opens.
    for _ in range(40):
        guest.screenshot(name)
        path = guest.log.with_name(f"{guest.log.stem}-{name}.png")
        with Image.open(path) as image:
            region = image.convert("RGB").crop((372, top, 486, top + 21))
            # 2FAS turns the digits red near the end of each period.
            ink = sum(min(region.getpixel((x, y))) < 140
                      for y in range(region.height) for x in range(region.width))
            # A dark start screen is not a row of digits.
            if 140 < ink < region.width * region.height // 3:
                return
        time.sleep(.5)
    check(False, f"missing token row on {name}")


def exercise(guest, socket, second_service=False):
    with pointer(guest, socket) as mouse:
        store = Store(guest, mouse)
        click = store.click
        store.open()
        store.install("2fas", "com.twofasapp")
        store.launch()
        time.sleep(4)
        guest.screenshot("welcome")
        for _ in range(4):
            click(512, 652)
            time.sleep(1.2)
        click(512, 298)
        time.sleep(4)
        guest.screenshot("home")
        click(578, 568)
        time.sleep(3)
        guest.screenshot("pair")

        def pair(title, fixture, name):
            click(470, 538)
            time.sleep(2)
            for key in title:
                guest.key(key)
            time.sleep(1)
            click(413, 532)
            # The stock desktop uses German Y/Z.
            for key in base64.b32encode(fixture).decode().lower():
                guest.key("shift-" + {"y": "z", "z": "y"}.get(key, key) if key.isalpha() else key)
                time.sleep(.14)
            time.sleep(2)
            click(513, 648)
            time.sleep(3)
            token_row(guest, name, 560)

        pair("test", b"12345678901234567890", "saved")  # public RFC 6238 vector
        click(*CLOSE_APP)
        guest.wait(rb"AXE_WINDOW_CLOSED 0", 20)
        time.sleep(2)
        guest.screenshot("closed")
        click(*FIRST_ACTION)
        guest.wait(rb"AXE_WINDOW_READY", 90)
        time.sleep(3)
        token_row(guest, "reopened", 398)
        if second_service:
            click(678, 568)
            time.sleep(3)
            pair("demo", bytes(20), "saved-second")
            click(*CLOSE_APP)
            guest.wait(rb"AXE_WINDOW_CLOSED 0", 25)
            time.sleep(2)
            click(*FIRST_ACTION)
            guest.wait(rb"AXE_WINDOW_READY", 90)
            token_row(guest, "restored-first", 398)
            token_row(guest, "restored-both", 500)
        click(*CLOSE_APP)
        guest.wait(rb"AXE_WINDOW_CLOSED 0", 20)
        print("PASS 2FAS Store launch and restart")


def cold_restart(args, disk, socket):
    # No network access on the second boot. Launcher must verify the installed
    # bytes and restore the local profile without a catalog refresh.
    with boot(args, disk, qmp=socket, standard_user=True) as guest:
        guest.open_terminal()
        if args.finder:
            guest.enter("/applications/finder.app/finder")
            guest.wait(rb"first_present tid=.*size=750x480", 45)
            time.sleep(2)
            with pointer(guest, socket) as mouse:
                mouse((215, 326), "left-down", "left-up")
                time.sleep(1)
                guest.screenshot("folder")
                mouse((383, 252), "left-down", "left-up", "left-down", "left-up", (804, 410))
                guest.wait(rb"PERM_NEEDED for '.*/Applications/2FAS Auth.app'", 25)
                time.sleep(2)
                guest.screenshot("permission")
                guest.allow()
        else:
            guest.enter("axe open com.twofasapp")
        guest.wait(rb"AXE_WINDOW_READY", 90)
        time.sleep(3)
        token_row(guest, "cold", 398)
        if args.second_service:
            token_row(guest, "cold-both", 500)
        with pointer(guest, socket) as mouse:
            mouse(CLOSE_APP, "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_CLOSED 0", 25)
        print("PASS 2FAS UID 1000 offline cold restart")


if __name__ == "__main__":
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--cold-restart", action="store_true",
                     help="also reboot a disposable overlay and reopen 2FAS offline")
    cli.add_argument("--second-service", action="store_true",
                     help="pair another synthetic service and verify both restored rows")
    cli.add_argument("--finder", action="store_true",
                     help="open via the personal Finder application on the offline boot")
    args = cli.parse_args()
    if args.finder and not args.cold_restart:
        cli.error("--finder requires --cold-restart")
    if not args.image:
        cli.error("--image is required")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        socket = str(Path(work) / "qmp")
        disk = args.image.resolve(strict=True)
        if args.cold_restart:
            with disk.open("rb") as stream:
                fmt = "qcow2" if stream.read(4) == b"QFI\xfb" else "raw"
            overlay = Path(work) / "cold.qcow2"
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", fmt,
                            "-b", disk, overlay], check=True)
            disk = overlay
        with boot(args, disk, install=args.cold_restart, fresh=True, qmp=socket,
                  online=True, standard_user=True) as guest:
            exercise(guest, socket, args.second_service)
            if args.cold_restart:
                time.sleep(5)
        if args.cold_restart:
            cold_restart(args, disk, str(Path(work) / "offline-qmp"))
