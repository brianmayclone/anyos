#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Copy Unicode text in both directions between Notepad++ and anyOS Notepad."""
from pathlib import Path
import re
import tempfile
import time

from common_base import ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from qmp_mouse import SCREEN, pointer
from run import check
from windows_nppconverter import DRIVE, extract_npp

NATIVE = "/Users/root/Documents/native.txt"
WINDOWS = DRIVE + "/win.txt"
FOX = "Native Grüße 🦊".encode()
KIWI = "Windows Äpfel 🥝".encode()


def verify(disk, output=None):
    files = read(disk, [NATIVE, WINDOWS])
    failed = []
    for path, expected in ((NATIVE, FOX + b"\n" + KIWI), (WINDOWS, KIWI + b"\r\n" + FOX)):
        data = files.get(path)
        if output and data is not None:
            (output / Path(path).name).write_bytes(data)
        if data != expected:
            failed.append(path)
        else:
            print(path, len(expected), "bytes verified")
    check(not failed, f"unexpected saved clipboard text in {failed}")


def exercise(guest, mouse):
    def keys(*names):
        for name in names:
            guest.key(name)
            time.sleep(.25)

    def focus(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(.4)

    guest.delay = .07
    guest.command("wxe setup", timeout=120)
    guest.enter(f"wxe run {DRIVE}/npp/notepad++.exe -nosession c:/win.txt")
    guest.wait(rb"wxe loader: loaded '[^']*/NppConverter/NppConverter\.dll'", 60)
    time.sleep(3)
    focus(455, 302)
    keys("ctrl-a", "ctrl-c")
    guest.screenshot("win-copy")
    guest.open_terminal()
    guest.enter("/Applications/Notepad.app/Notepad " + NATIVE)
    spawn = rb"spawn: '/Applications/Notepad\.app/Notepad' -> T(\d+) "
    tid = re.search(spawn, guest.wait(spawn, 30))[1]
    guest.wait(rb"first_present tid=" + tid + rb" win=\d+ size=760x540", 30)
    time.sleep(1)
    focus(500, 320)
    keys("ctrl-end", "ret", "ctrl-v")
    guest.screenshot("native-pasted")
    keys("ctrl-s", "ctrl-home", "shift-end", "ctrl-c")
    guest.screenshot("native-copy")
    keys("alt-f4")
    time.sleep(1)
    focus(86, 291)
    keys("ctrl-end", "ret", "ctrl-v")
    guest.screenshot("win-pasted")
    keys("ctrl-s")
    time.sleep(1)
    guest.open_terminal()
    guest.command("sync", expected_status=0)


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--zip", type=Path, required=True)
    args = cli.parse_args()
    check(SCREEN == (1024, 768), "requires the default 1024x768 desktop")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    args.persistent_overlay = True
    args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]
    disk = args.output / "run.qcow2"
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        extract_npp(args.zip, work)
        (work / "native.txt").write_bytes(FOX)
        (work / "win.txt").write_bytes(KIWI)
        overlay(args.base, disk, [(work / "npp", DRIVE + "/npp"),
                                  (work / "native.txt", NATIVE), (work / "win.txt", WINDOWS)])
    try:
        with tempfile.TemporaryDirectory() as tmp:
            qmp = tmp + "/qmp"
            with boot(args, disk, fresh=True, qmp=qmp, online=False) as guest:
                with pointer(guest, qmp, .07) as mouse:
                    exercise(guest, mouse)
        verify(disk, args.output)
    finally:
        disk.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
