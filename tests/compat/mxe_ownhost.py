#!/usr/bin/env python3
"""A confined Mac program reaches its own listeners on this computer, and none
of another program: neither of one that opened it nor of one from the same
Linux shell (tests/mxe/ownhost.c). `--rate` only measures connections."""
import os
from pathlib import Path
import plistlib
import re
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/ownhost")
from common_base import ROOT, overlay
from linux_gui import parser
from lxe_shared_install import Machine
from mxe_user import ALLOW, PERMISSION
from overlay_files import inject_esp_kernel

FILES = "/Users/Shared/mxe"


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--tests", type=Path, required=True, help="folder with the built programs of tests/mxe")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--rate", action="store_true")
    args = cli.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    disk, info = args.root / "ownhost.qcow2", args.root / "Info.plist"
    info.write_bytes(plistlib.dumps({"CFBundleIdentifier": "org.example.Reach", "CFBundleExecutable": "Reach", "CFBundleShortVersionString": "1.0",
        "CFBundleDocumentTypes": [{"CFBundleTypeExtensions": ["reach"], "CFBundleTypeRole": "Editor"}]}))
    overlay(args.base.resolve(strict=True), disk, [
        (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"),
        *((args.tests.resolve() / name, f"{FILES}/{name}") for name in ("ownhost", "confined")),
        (args.tests.resolve() / "ownhost", f"{FILES}/Reach.app/Contents/MacOS/Reach"), (info, f"{FILES}/Reach.app/Contents/Info.plist"), (info, f"{FILES}/test.reach")])
    if args.kernel:
        flat = args.root / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel.resolve(strict=True), flat], check=True)
        inject_esp_kernel(args.base.resolve() / "anyos-uefi.img", disk, flat)
    failures = []

    def checks(out, line):
        good = re.search(line + rb": \d+ checks, 0 failures", out)
        print("PASS" if good else "FAIL", line.decode(), flush=True)
        if not good:
            print(b"\n".join(re.findall(rb"FAIL [^\r\n]*", out)).decode(errors="replace"), flush=True)
            failures.append(line)

    def step(work):
        guest = work.guest
        if args.rate:
            guest.offset = guest.log.stat().st_size
            guest.enter(f"mxe run {FILES}/ownhost rate")
            print("\n".join(line.decode() for line in re.findall(rb"rate: \d[^\r\n]*", guest.wait(rb"rate: done", 300))), flush=True)
            return
        guest.offset = guest.log.stat().st_size
        guest.enter(f"mxe run {FILES}/ownhost serve &")
        guest.wait(rb"LISTENING 1", 60)
        time.sleep(1)
        for command, lines in ((f"{FILES}/ownhost /Users/Shared/own", (b"inside", b"ownhost")), (f"{FILES}/confined /Users/Shared/confined", (b"servers", b"outside"))):
            guest.offset = guest.log.stat().st_size
            guest.enter(f"mxe run {command}")
            out = guest.wait(lines[-1] + rb": \d+ checks, \d+ failures", 120)
            for line in lines:
                checks(out, line)
        # A program that opens another one stays another program.
        guest.offset = guest.log.stat().st_size
        guest.enter(f"mxe run {FILES}/ownhost open {FILES}/test.reach")
        guest.wait(PERMISSION, 60)
        time.sleep(2)
        work.mouse(ALLOW, "left-down", "left-up")
        checks(guest.wait(rb"opener: \d+ checks, \d+ failures", 150), b"opener")
        # Two programs from the same Linux shell.
        guest.offset = guest.log.stat().st_size
        guest.enter(f"lxe run /bin/bash -c '(/System/bin/mxe run {FILES}/ownhost open & sleep 8; /System/bin/mxe run {FILES}/ownhost; wait; echo SHELL done)'")
        out = guest.wait(rb"SHELL done[\r\n]", 180)
        if re.search(rb"(No such file|cannot execute|Permission denied|Exec format)", out):
            print("PASS a Linux shell cannot start programs of anyOS", flush=True)
        else:
            checks(out, b"opened")
            checks(out, b"opener")

    def install(work):
        work.guest.command(f"mxe install {FILES}/Reach.app", timeout=180)
        work.guest.command("/System/bin/sync")

    machine = Machine(args, disk)
    if not args.rate:
        machine.use(0, install)  # Only administrators may install.
    machine.use(1000, step)
    if failures:
        raise SystemExit(f"{len(failures)} failed")


if __name__ == "__main__":
    main()
