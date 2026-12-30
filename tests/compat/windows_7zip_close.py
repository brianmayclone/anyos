#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Install the supplied 7-Zip 25.01 x64 EXE offline and close 7zFM twice (#2415)."""
import argparse
import hashlib
from pathlib import Path
import re
import tempfile
import time

from common_base import overlay
from linux_gui import boot
from run import check
from windows_apps import FAULT, FINISHED, HOST
from windows_setup_exit import check_setup, clean_base

SHA256 = "78afa2a1c773caf3cf7edf62f857d2a8a5da55fb0fff5da416074c0d28b2b55f"
DRIVE = "/System/var/wxe/drive_c"
SETUP = DRIVE + "/setup.exe"
MANAGER = DRIVE + "/Program Files/7-Zip/7zFM.exe"


def install(guest):
    block = guest.command(f"wxe run {SETUP} /S", expected_status=0)
    check_setup(block, SETUP)


def close_manager(guest, name, *, exercise=None):
    start = guest.offset
    guest.enter(f"wxe run -- {MANAGER}")
    spawn = rb"wxe spawn: '" + re.escape(MANAGER.encode()) + rb"' -> T(\d+) \(pe32\+,"
    block = guest.wait(spawn + rb"|\[ERROR\]|" + FINISHED, 30)
    match = re.search(spawn, block)
    check(match, "expected the installed x64 File Manager")
    tid = match[1]
    block = guest.wait(HOST + b"|" + FINISHED, 30)
    host = re.search(HOST, block)
    check(host, "no window host")
    present = rb"first_present tid=" + rb"(?:\[\d+\] wxe [^\n]*\n)*" + host[1] + rb" win="
    check(re.search(present, guest.wait(present + b"|" + FINISHED, 30)), "no window")
    time.sleep(2)
    guest.screenshot(name)
    if exercise is not None:
        exercise(guest, name)
    with guest.log.open("rb") as stream:
        stream.seek(start)
        check(not re.search(FINISHED, stream.read()), "ended before Alt+F4")
    guest.key("alt-f4")
    guest.offset = start
    block = guest.finish_windows(0, 30)
    check(re.search(rb"wxe run: process " + tid + rb" exited with 0\b", block), "wrong process")
    check(not re.search(FAULT + rb"|\[FATAL\]", block), "guest diagnostic during File Manager run")
    print(name, "7zFM", int(tid), "Alt+F4 exit 0", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installer", type=Path)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--expected-commit", help="release commit or at least ten hex digits")
    args = parser.parse_args()
    base = clean_base(args.build / "common-base/clean", args.expected_commit)
    args.output = Path(tempfile.mkdtemp(dir=args.build.resolve(), prefix="zip-close-"))
    print("Logs and screenshots", args.output, flush=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        setup = Path(tmp) / "setup.exe"
        setup.write_bytes(args.installer.read_bytes())
        check(hashlib.sha256(setup.read_bytes()).hexdigest() == SHA256, "expected 7z2501-x64.exe")
        disk = Path(tmp) / "vm.qcow2"
        overlay(base, disk, [(setup, SETUP)])
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.command("wxe setup")
            install(guest)
            for name in ("first", "reopen"):
                close_manager(guest, name)


if __name__ == "__main__":
    main()
