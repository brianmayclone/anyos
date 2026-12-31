#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Notepad saves a file whose path has more than 256 bytes (#2441) and opens a
file of the folder of the Terminal (#2431), and nvi keeps to its window (#2856). --native names a sysroot with
newly built programs, without it the programs of the shared base run."""
import argparse
from pathlib import Path
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot

NEW = ("/System/bin/nvi", "/Libraries/libanyui.so", "/Applications/Notepad.app/Notepad",
       "/Applications/Terminal.app/Terminal", "/System/Sessionhost", "/System/bin/mkdir", "/System/bin/cp")
PART = "deep-folder-with-a-long-name-0123456789-0123456789-0123456789"


def dialogs(guest):
    guest.enter("cd /tmp")
    guest.enter(f"part={PART}")
    for _ in range(5):
        guest.command("mkdir $part", 20)
        guest.enter("cd $part")  # built into the shell, no process ends
    guest.command("sync")
    guest.enter("/Applications/Notepad.app/Notepad")
    time.sleep(5)
    guest.enter("saved in a deep folder")
    guest.key("ctrl-s")
    time.sleep(2)
    guest.screenshot("save-dialog")
    guest.key("ctrl-a")
    guest.enter("note.txt")  # in the folder of the Terminal
    time.sleep(2)
    guest.screenshot("saved")
    guest.key("alt-f4")
    time.sleep(2)
    guest.command("grep deep note.txt", 20)
    guest.enter("name=note.txt")
    guest.command("cp note.txt ${name%.txt}-2.txt", 20)
    guest.command("grep deep note-2.txt", 20)
    guest.command("for f in note*.txt; do cp $f loop-$f; done", 30)  # typed, not in a script
    guest.command("grep deep loop-note-2.txt", 20)
    print("PASS Notepad saved a file with a path of", len("/tmp") + 5 * (len(PART) + 1) + len("/note.txt"), "bytes")


def relative(guest):
    """An application started in the Terminal finds a file of its folder (#2431)."""
    guest.enter("/Applications/Notepad.app/Notepad note.txt")
    time.sleep(4)
    guest.screenshot("relative")
    guest.key("ctrl-home")
    guest.enter("opened by its name")
    guest.key("ctrl-s")
    time.sleep(1)
    guest.key("alt-f4")
    time.sleep(1)
    guest.command("grep opened note.txt", 20)
    guest.command("grep deep note.txt", 20)
    print("PASS Notepad opened and saved a file named without its folder")


def editor(guest):
    guest.enter("nvi /tmp/lines.txt")
    time.sleep(2)
    guest.screenshot("nvi")
    guest.enter(":q")
    time.sleep(1)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--output", required=True, type=Path)
    cli.add_argument("--native", type=Path)
    cli.add_argument("--dialogs-only", action="store_true")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    base = (ROOT / "current").resolve(strict=True)
    files = [((args.native / path.lstrip("/")).resolve(strict=True), path) for path in NEW] if args.native else []
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        disk = Path(work) / "paths.qcow2"
        overlay(base, disk, files)
        with boot(args, disk, fresh=True) as guest:
            guest.command("ls /System > /tmp/lines.txt")
            editor(guest)
            dialogs(guest)
            if not args.dialogs_only:
                relative(guest)


if __name__ == "__main__":
    main()
