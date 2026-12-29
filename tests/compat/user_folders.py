#!/usr/bin/env python3
"""The personal folders of the administrator: nothing of them is in /, and old names still work.

Usage: user_folders.py --output FOLDER --image DISK [--nvme]
DISK is an image of anyOS. It is not changed. See docs/user-folders.md."""
import os
from pathlib import Path
import re
import subprocess
import sys

from linux_gui import boot, parser
from run import check, guest_diagnostics

FOLDERS = ("Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos")
# What the system itself has in /. Everything else there would be personal.
SYSTEM = {"Applications", "Libraries", "System", "Users", "Volumes", "boot", "dev", "install", "media", "mnt",
          "proc", "src", "swap", "tmp"}


def names(output):
    """What `ls -1` has written. The log of the kernel is in between."""
    text = re.sub(r"\x1b\[[0-9;]*m", "", output.replace(b"\r", b"").decode(errors="replace"))
    lines = text.split("\n")
    return {line.strip().rstrip("/") for line in lines if re.fullmatch(r"\.?[\w. -]+/?", line.strip())}


def verify(guest):
    with guest.step("nothing personal in /"):
        found = names(guest.command("ls -a -1 /"))
        check("System" in found and "Users" in found, f"the list was not read: {sorted(found)}")
        personal = {name for name in found if name in FOLDERS or name.startswith(".") and name not in (".", "..")}
        check(not personal, f"personal in /: {sorted(personal)}")
        print("in /:", sorted(found & SYSTEM), "other:", sorted(found - SYSTEM), flush=True)
    with guest.step("all six folders"):
        found = names(guest.command("ls -1 /Users/root"))
        check(set(FOLDERS) <= found, f"missing: {sorted(set(FOLDERS) - found)}")
    with guest.step("old names lead to the new place"):
        guest.command("cp /System/users/group /Downloads/old.txt")
        guest.passes(b"root:0:", "cat /Users/root/Downloads/old.txt", "written with the old name")
        guest.passes(b"root:0:", "cat /downloads/old.txt", "read with the old name")
        guest.command("rm /Downloads/old.txt")
        guest.command("cat /Users/root/Downloads/old.txt", expected_status=1)
    with guest.step("the home folder"):
        guest.command("cp /System/users/group ~/home.txt")
        guest.passes(b"root:0:", "cat /Users/root/home.txt", "~ is /Users/root")
    with guest.step("still nothing in /"):
        found = names(guest.command("ls -a -1 /"))
        check(not found & {*FOLDERS, "home.txt"}, f"new in /: {sorted(found)}")


def main():
    args = parser().parse_args()
    check(args.image is not None, "--image is missing")
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "guest.qcow2"
    disk.unlink(missing_ok=True)
    image = args.image.resolve(strict=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", image, disk], check=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "anyOS System/User folders")
    try:
        with boot(args, disk, fresh=True) as guest:
            verify(guest)
            failures = guest.failures
            guest.screenshot("folders")
        problems = guest_diagnostics((args.output / "verify.log").read_bytes())
    finally:
        disk.unlink(missing_ok=True)
    for problem in [*failures, *problems]:
        print("FAIL", problem, flush=True)
    print("USER_FOLDERS_" + ("FAILED" if failures or problems else "OK"), flush=True)
    return bool(failures or problems)


if __name__ == "__main__":
    sys.exit(main())
