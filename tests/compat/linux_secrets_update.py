#!/usr/bin/env python3
"""Secrets that Linux programs stored with the version before are still there
after an update, and those that were removed stay away.

The base image has the version before. Needs the network for libsecret-tools."""
import os
from pathlib import Path
import re
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE/Secrets update")
from common_base import ROOT, overlay
from linux_gui import HERE, check, parser
from lxe_shared_install import ADMIN, Machine

NEW = "/Users/Shared/new"
LINUX = "/System/var/lxe/rootfs"


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--new", nargs=2, action="append", required=True, metavar=("HOST", "GUEST"), help="file of the new version")
    cli.add_argument("--file", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"), help="newer file that both versions can use, like libanyui.so")
    args = cli.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    disk = args.root / "secrets.qcow2"
    files = [(Path(host).resolve(strict=True), f"{NEW}/{n}") for n, (host, _) in enumerate(args.new)]
    files += [(Path(host).resolve(strict=True), target) for host, target in args.file]
    overlay(args.base.resolve(strict=True), disk, [(HERE / "linux_secrets_guest.sh", f"{LINUX}/opt/secrets.sh"), *files])
    machine = Machine(args, disk)

    def step(guest, name, shell="/bin/sh"):
        out = guest.command(f"lxe gui --user {shell} /opt/secrets.sh {name}", 120)
        check(b"LXE_SECRETS_OK " + name.encode() in out, f"{name} failed")
        print("PASS", name, flush=True)

    def swap(guest, version):
        guest.command("svc stop keyringd")
        for n, (_, target) in enumerate(args.new):
            guest.command(f"cp {NEW}/{version}{n} {target}")
        guest.command("svc start keyringd")
        time.sleep(2)

    def before(work):
        guest = work.guest
        guest.command("lxe apt install -y libxcb1 libsecret-tools dbus-daemon dbus-bin dbus-session-bus-common", 600)
        step(guest, "write")
        step(guest, "other", "/bin/dash")
        found = guest.command(f"find /System/keyring/{ADMIN} -type f")
        index = re.findall(rb"(/System/keyring/\d+/\w+/[0-9a-f]+" + b"/index".hex().encode() + rb")\b", found)
        check(index, "no list of the version before")
        index = index[0].decode()
        # As if removing the third one had ended half way.
        guest.command(f"cp {index} /Users/Shared/index")
        step(guest, "third")
        guest.command(f"cp /Users/Shared/index {index}")
        for n, (_, target) in enumerate(args.new):
            guest.command(f"cp {target} {NEW}/before-{n}")
        swap(guest, "")
        step(guest, "update")
        step(guest, "other", "/bin/dash")
        # Nobody offers the way back, but it must not destroy anything.
        swap(guest, "before-")
        step(guest, "back")
        swap(guest, "")
        guest.command("/System/bin/sync")

    machine.use(ADMIN, before)
    machine.use(ADMIN, lambda work: step(work.guest, "updated"))


if __name__ == "__main__":
    main()
