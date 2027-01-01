#!/usr/bin/env python3
"""Drag a Finder file and paste Notepad text into a Linux X11 window.

Use --build with an installed LXE base. The only Linux fixture is a static
XCB client. It checks the URI, the bytes read from the shared file, and the
UTF-8 selection separately. No network connection or package install is needed.
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from PIL import Image, ImageChops

from common_base import ROOT, overlay
from linux_gui import HERE, boot, check, parser
from qmp_mouse import SCREEN, pointer


def prepare(args):
    client = args.output / "transfer"
    subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-static",
                    HERE / "linux_x11_transfer.c", "-lxcb", "-lXau", "-lXdmcp",
                    "-o", client], check=True)
    sample = args.output / "sample.txt"
    sample.write_bytes("Grüße 🐧".encode("utf-8"))
    disk = args.output / "guest.qcow2"
    overlay(args.build, disk, [
        (client, "/System/var/lxe/rootfs/opt/transfer"),
        (sample, "/Users/root/Documents/Grüne Wiese.txt"),
        (sample, "/Users/root/Desktop/Feld.txt"),
        *((Path(host).resolve(strict=True), dest) for host, dest in args.replace),
    ])
    return disk


def exercise(guest, mouse, only):
    def click(x, y):
        mouse((x, y), "down", "up")

    def hold(x, y, u, v):
        mouse((x, y), "down", *((x + (u - x) * i // 16, y + (v - y) * i // 16)
                                for i in range(1, 17)))
        time.sleep(.5)

    def shot(name):
        guest.screenshot(name)
        return guest.log.with_name(f"{guest.log.stem}-{name}.png")

    def mark():
        guest.offset = guest.log.stat().st_size
        return guest.offset

    def events(start):
        return guest.log.read_bytes()[start:]

    def paste(where, key, kind):
        click(*where)
        guest.wait(rb"TRANSFER click", 10)
        time.sleep(.5)
        start = mark()
        guest.key(key)
        guest.wait(rb"TRANSFER paste \w+ match=\d ok=\d", 10)
        shot("paste-" + kind)
        log = events(start)
        check(log.count(b"TRANSFER request") == log.count(b"TRANSFER paste ") == 1
              and b"TRANSFER paste " + kind.encode() + b" match=1 ok=1" in log,
              f"{kind} selection missing, duplicated or incorrect")
        print("PASS paste", kind, flush=True)

    if only == "large":
        # Close the sender so a local X11 selection cannot satisfy the paste.
        for mode, key in [("--large", "ctrl-c"), ("--overflow", "ctrl-c"), ("--large", "ctrl-v")]:
            start = mark()
            guest.enter("lxe gui --user /opt/transfer " + mode)
            guest.wait(rb"TRANSFER ready fixture=1", 60)
            time.sleep(1)
            click(512, 400)
            guest.wait(rb"TRANSFER click", 10)
            guest.key(key)
            if key == "ctrl-c":
                size = b"1048577" if mode == "--overflow" else b"204800"
                guest.wait(rb"TRANSFER provided text bytes=" + size, 15)
                time.sleep(1)
                if mode == "--overflow":
                    shot("too-large")
            else:
                guest.wait(rb"TRANSFER request", 10)
                log = guest.wait(rb"TRANSFER paste \w+ match=\d ok=\d", 15)
                check(b"TRANSFER paste text match=1 ok=1" in log, "large text changed or missing")
            guest.key("ctrl-q")
            guest.wait(guest.done, 30)
            log = events(start)
            launch = re.search(rb"spawn: '/System/bin/lxegui' -> T(\d+) ", log)
            check(launch and re.search(rb"lxe exit: tid=\d+ parent=" + launch[1] + rb" code=0 ", log),
                  "the Linux clipboard client did not exit successfully")
            time.sleep(1)
        print("PASS 200 KiB UTF-8 across X11 client restarts", flush=True)
        return

    guest.enter("lxe gui --user /opt/transfer")
    guest.wait(rb"TRANSFER ready fixture=1", 60)
    time.sleep(2)
    hold(510, 316, 854, 318)  # Keep the right side visible beside Notepad.
    mouse("up")
    click(822, 400)
    guest.wait(rb"TRANSFER click", 10)
    if only != "text":
        click(363, 724)  # Finder
        time.sleep(2)
        click(148, 294)  # Documents
        time.sleep(1)
        hold(320, 119, 202, 480)
        mouse("up")
        shot("documents")

    if only in ("all", "drag"):
        start = mark()
        hold(210, 583, 862, 390)
        over = shot("over")
        guest.key("esc")
        mouse("up")
        cancelled = shot("cancelled")
        # A silent target alone cannot tell a cancelled drag from a missed row.
        with Image.open(over) as a, Image.open(cancelled) as b:
            area = (855, 372, 901, 431)
            delta = ImageChops.difference(a.crop(area).convert("RGB"), b.crop(area).convert("RGB"))
            check(sum(delta.convert("L").histogram()[32:]) > 120, "missing drag icon change on Escape")
        click(852, 404)
        guest.wait(rb"TRANSFER click", 10)
        check(not re.search(rb"TRANSFER (drop|drag )", events(start)), "Escape delivered a file")
        print("PASS Escape", flush=True)

        start = mark()
        hold(210, 583, 862, 390)
        shot("held")
        check(b"TRANSFER drop" not in events(start), "drop before mouse release")
        mouse("up")
        guest.wait(rb"TRANSFER drag files match=\d ok=\d", 10)
        shot("released")
        log = events(start)
        check(log.count(b"TRANSFER drop") == log.count(b"TRANSFER drag ") == 1
              and re.search(rb"TRANSFER enter files=1.*TRANSFER drop.*TRANSFER drag files match=1 ok=1",
                            log, re.S), "expected exactly one successful Finder drop")
        print("PASS Finder drop", flush=True)

    if only != "drag":
        mouse((960, 167), "down", "up", "down", "up")  # Feld.txt on the desktop
        time.sleep(2)
        shot("notepad-access")
        click(687, 469)  # Turn off printing in the first-use dialog.
        click(605, 528)
        time.sleep(2)
        guest.key("ctrl-a")
        guest.key("ctrl-c")
        shot("selected")
        paste((946, 400), "ctrl-v", "text")


def main():
    cli = parser()
    cli.description = __doc__
    cli.set_defaults(build=ROOT / "lxe")
    cli.add_argument("--replace", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    cli.add_argument("--only", choices=["all", "drag", "text", "large"], default="all")
    args = cli.parse_args()
    if args.image or args.kernel or SCREEN != (1024, 768):
        cli.error("requires a fresh LXE overlay and the default 1024x768 desktop")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE/Finder and Notepad transfers")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = prepare(args)
    args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci,id=xh", "-device", "usb-tablet,bus=xh.0"]
    with tempfile.TemporaryDirectory() as work:
        qmp = work + "/q"
        with boot(args, disk, qmp=qmp, fresh=True) as guest, pointer(guest, qmp, .085) as mouse:
            exercise(guest, mouse, args.only)


if __name__ == "__main__":
    main()
