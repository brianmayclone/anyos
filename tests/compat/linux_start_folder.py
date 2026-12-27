#!/usr/bin/env python3
"""Linux programs start in the home folder of the account, not in "/" where
nothing can be saved, also when their desktop entry has options (as Kate's).
--launcher FILE puts a freshly built lxe-user into the shared image."""
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check

HOME = "/home/lxe-0"
SCRIPT = """#!/bin/sh
pwd > "$HOME/start-$1"
"""
# Name of the case, options of the program, folder it has to start in.
CASES = [("plain", "", HOME), ("option", " -b", HOME), ("absolute", " --file=/etc/passwd", HOME),
         ("new", " new.txt", HOME), ("existing", " etc/passwd", "/"), ("assigned", " --file=etc/passwd", "/")]


def main():
    cli = parser()
    cli.add_argument("--launcher", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    script = args.output / "start.sh"
    script.write_text(SCRIPT)
    script.chmod(0o755)
    changed = [(script, "/System/var/lxe/rootfs/opt/start.sh")]
    if args.launcher:
        changed.append((args.launcher.resolve(strict=True), "/System/var/lxe/rootfs/usr/local/bin/lxe-user"))
    disk = args.output / "test.qcow2"
    overlay((ROOT / "current").resolve(strict=True), disk, changed)
    wrong = []
    with boot(args, disk, fresh=True) as guest:
        guest.open_terminal()
        for name, options, folder in CASES:
            guest.command(f"lxe gui --user /opt/start.sh {name}{options}")
            out = guest.command(f"lxe run --user /bin/cat {HOME}/start-{name}")
            right = b"\n" + folder.encode() + b"\n" in out.replace(b"\r", b"")
            print("PASS" if right else "FAIL", name, "starts in", folder, flush=True)
            if not right:
                wrong.append(name)
    check(not wrong, f"wrong folder: {wrong}")
    print("PASS Linux programs start in the home folder", flush=True)


if __name__ == "__main__":
    main()
