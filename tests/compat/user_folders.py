#!/usr/bin/env python3
"""The personal folders of the administrator: nothing of them is in /, and old names still work.

Usage: user_folders.py --output FOLDER --image DISK [--nvme]
                       [--file SOURCE=TARGET]... [--start COMMAND]...
DISK is an image of anyOS. It is not changed. --file copies a program into the guest,
--start starts one, and then there must still be nothing personal in /.
See docs/user-folders.md."""
import os
from pathlib import Path
import re
import subprocess
import sys

from linux_gui import boot, parser
from overlay_files import inject
from run import check, guest_diagnostics

FOLDERS = ("Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos")
# What the system itself has in /. Everything else there would be personal.
SYSTEM = {"Applications", "Libraries", "System", "Users", "Volumes", "boot", "dev", "install", "media", "mnt",
          "proc", "src", "swap", "tmp"}
SCRIPT = "/System/start-programs.sh"


def names(output):
    """What `ls -1` has written. The log of the kernel is in between."""
    text = re.sub(r"\x1b\[[0-9;]*m", "", output.replace(b"\r", b"").decode(errors="replace"))
    lines = text.split("\n")
    return {line.strip().rstrip("/") for line in lines if re.fullmatch(r"\.?[\w. -]+/?", line.strip())}


def nothing_personal(output):
    found = names(output)
    check("System" in found and "Users" in found, f"the list was not read: {sorted(found)}")
    personal = {name for name in found if name in FOLDERS or name.startswith(".") and name not in (".", "..")}
    check(not personal, f"personal in /: {sorted(personal)}")
    print("in /:", sorted(found & SYSTEM), "other:", sorted(found - SYSTEM), flush=True)


def verify(guest):
    with guest.step("nothing personal in /"):
        nothing_personal(guest.command("ls -a -1 /"))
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


def started(guest, commands):
    """One script starts all of them, because their windows take the keyboard."""
    with guest.step("nothing personal in / after programs were started"):
        output = guest.command(f"sh {SCRIPT}", 120 + 40 * len(commands))
        for command in commands:
            print("started:", command, flush=True)
        nothing_personal(output)


def main():
    cli = parser()
    cli.add_argument("--file", action="append", default=[], help="SOURCE=TARGET, one more file or folder for the guest")
    cli.add_argument("--start", action="append", default=[], help="command that starts a program")
    args = cli.parse_args()
    check(args.image is not None, "--image is missing")
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "guest.qcow2"
    disk.unlink(missing_ok=True)
    image = args.image.resolve(strict=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", image, disk], check=True)
    if args.start:
        script = args.output / "start.sh"
        script.write_text("".join(f"{command} &\nsleep 20\n" for command in args.start) + "ls -a -1 /\n")
        inject(image, disk, [*((Path(source).resolve(strict=True), target) for source, target in
                               (item.split("=", 1) for item in args.file)), (script, SCRIPT)])
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "anyOS System/User folders")
    try:
        with boot(args, disk, fresh=True) as guest:
            verify(guest)
            if args.start:
                started(guest, args.start)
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
