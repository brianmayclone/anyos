#!/usr/bin/env python3
"""Accounts cannot change, delete, replace or prepare what others keep in /tmp."""
import os
from pathlib import Path
import re
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Drivers/Shared folder")
from common_base import DISK, ROOT, overlay
from linux_gui import parser
from lxe_shared_install import Machine
from overlay_files import inject_esp_kernel

BIN = "/System/bin/"


def main():
    cli = parser()
    cli.add_argument("--crontab", type=Path, required=True)
    cli.add_argument("--flat", type=Path, help="flat kernel to test instead of that of the base")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--account", default="anna")
    args = cli.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    disk = args.root / "tmp.qcow2"
    files, base = [(args.crontab.resolve(strict=True), BIN + "crontab")], args.base
    if args.flat:
        files.append((args.flat.resolve(strict=True), "/System/krnl64"))
    overlay(base, disk, files)
    if args.flat:
        inject_esp_kernel(base.resolve() / DISK, disk, args.flat)
    failures = []

    def test(work):
        guest = work.guest

        def attempt(command):
            guest.offset = guest.log.stat().st_size
            guest.enter(BIN + command)
            out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
            return int(re.findall(rb"code=(\d+) ", out)[-1]) == 0, out

        def expect(good, what, out=b""):
            print("PASS" if good else "FAIL", what, flush=True)
            if not good:
                print(out[-600:].decode(errors="replace"), flush=True)
                failures.append(what)

        _, out = attempt("stat /tmp")
        print(out[-300:].decode(errors="replace"))
        for name in ("a", "b"):
            guest.command(f"{BIN}cp /System/bin/echo /tmp/of-root-{name}")
        before = re.findall(rb"Size: (\d+)", attempt("stat /tmp/of-root-b")[1])
        assert len(before) == 1, "stat does not tell the size"
        # The accounts of the test image have no password. `su` runs a shell of its own.
        own, guest.offset = guest.done, guest.log.stat().st_size
        guest.enter(BIN + "su " + args.account)
        time.sleep(3)
        guest.enter("")
        shell = re.findall(rb"spawn: '/System/bin/sh' -> T(\d+)", guest.wait(rb"spawn: '/System/bin/sh' -> T\d+", 30))[-1]
        guest.done = re.sub(rb"parent=\d+", b"parent=" + shell, own)
        time.sleep(3)
        _, out = attempt("id")
        expect(b"uid=1000" in out, "the other account", out)
        if failures:
            return  # Everything below would only show what root may do.
        for command in ("rm /tmp/of-root-a", "mv /tmp/of-root-a /tmp/x", "mv /tmp/mine /tmp/of-root-b", "cp /tmp/mine /tmp/of-root-b"):
            attempt("cp /System/bin/ls /tmp/mine")
            _, out = attempt(command)
            _, now = attempt("ls /tmp")
            _, size = attempt("stat /tmp/of-root-b")
            same = re.findall(rb"Size: (\d+)", size) == before
            expect(b"of-root-a" in now and same and b"mine" in now, "refused: " + command, out + now)
        done, out = attempt("rm /tmp/mine")
        expect(done, "own files can be deleted", out)
        guest.command(BIN + "mkdir /tmp/user-0")
        guest.enter("exit")
        guest.done = own
        time.sleep(3)
        _, out = attempt("crontab -e")
        expect(b"no protected folder" in out, "a folder that somebody prepared is not used", out)

    Machine(args, disk).use(0, test)
    if failures:
        raise SystemExit(f"{len(failures)} failed")


if __name__ == "__main__":
    main()
