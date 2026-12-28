#!/usr/bin/env python3
"""Passwords of a Mac program are in the anyOS keyring: they are there after a
restart, and no other program or account finds them."""
import os
from pathlib import Path
import re

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/passwords")
from common_base import ROOT, overlay
from linux_gui import parser
from lxe_shared_install import Machine
from mac_package import package

FILES = "/Users/Shared/mxe"
FIRST, SECOND = (f"/Applications/{name}.app/Contents/MacOS/{name}" for name in ("First", "Second"))
SEEN = "/Users/Shared/passwords.txt"


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--program", type=Path, required=True, help="program of tests/mxe/passwords.m")
    cli.add_argument("--service", type=Path, help="a newer keyringd")
    cli.add_argument("--library", action="append", default=[], metavar="FILE=TARGET", help="a newer library of MXE")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    args = cli.parse_args()
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    extra = [(args.program.resolve(strict=True), f"{FILES}/copy")]
    for name in ("First", "Second"):
        package(args.root / f"{name}.pkg", name, args.program.read_bytes(), [])
        extra.append((args.root / f"{name}.pkg", f"{FILES}/{name}.pkg"))
    wrong = args.root / "wrong"
    wrong.write_text("no library")
    extra += [(wrong, f"{FILES}/wrong/{name}") for name in ("libSystem.B.dylib", "libobjc.A.dylib", "AppKit.framework/AppKit", "AppKit.framework/Versions/C/AppKit")]
    if args.service:
        extra.append((args.service.resolve(strict=True), "/System/bin/keyringd"))
    for pair in args.library:
        source, target = pair.split("=", 1)
        extra.append((Path(source).resolve(strict=True), target))
    disk = args.root / "passwords.qcow2"
    overlay(args.base.resolve(strict=True), disk, [
        (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"), *extra])
    machine = Machine(args, disk)
    failures = []

    def expect(work, what, command, password):
        out = work.guest.command(command, timeout=180)
        found = re.findall(rb"PASSWORD (\S+) status (-?\d+) attributes (\d+)\.", out)
        wanted = (b"none", b"-25300", b"0") if password is None else (password.encode(), b"0", b"4")
        good = found and found[-1] == wanted and b"CHANGE" not in out
        print("PASS" if good else "FAIL", what, found, flush=True)
        if not good:
            print(out[-600:].decode(errors="replace"), flush=True)
            failures.append(what)

    def install(work):
        for name in ("First", "Second"):
            work.guest.command(f"mxe install {FILES}/{name}.pkg", timeout=180)
        work.guest.command("/System/bin/sync")

    def keep(work):
        expect(work, "nothing at the beginning", f"mxe run {FIRST}", None)
        expect(work, "a new password", f"mxe run {FIRST} keep one", "one")
        expect(work, "it is there after the end of the program", f"mxe run {FIRST}", "one")
        expect(work, "it can be changed", f"mxe run {FIRST} keep two", "two")
        expect(work, "another program does not find it", f"mxe run {SECOND}", None)
        expect(work, "nor one with a path that only looks like it", f"mxe run /Applications/First.app/../Second.app/Contents/MacOS/Second", None)
        expect(work, "nor a program that is not installed", f"mxe run {FILES}/copy", None)
        # These would load code of anybody into the program. They have no effect
        # here: with one, the program could not even start.
        for name in ("DYLD_INSERT_LIBRARIES", "DYLD_FORCE_FLAT_NAMESPACE"):
            work.guest.enter(f"export {name}={FILES}/wrong/libSystem.B.dylib")
        for name in ("DYLD_LIBRARY_PATH", "DYLD_FRAMEWORK_PATH", "DYLD_ROOT_PATH", "DYLD_FALLBACK_LIBRARY_PATH", "DYLD_VERSIONED_LIBRARY_PATH"):
            work.guest.enter(f"export {name}={FILES}/wrong")
        expect(work, "no other library gets into the program", f"mxe run {FIRST}", "two")
        work.guest.enter("export MXE_ROOT=/System/mxe/root")
        expect(work, "nor one with other libraries", f"mxe run {FIRST}", None)
        work.guest.command("/System/bin/sync")

    def again(work):
        expect(work, "it is there after a restart", f"mxe run {FIRST}", "two")
        work.guest.command(f"/System/bin/rm {SEEN}")
        work.guest.command("mxe launch /Applications/First.app", timeout=180)
        expect(work, "also when the desktop starts the program", f"/System/bin/cat {SEEN}", "two")

    def other_account(work):
        expect(work, "another account does not find it", f"mxe run {FIRST}", None)

    def forget(work):
        expect(work, "it can be removed", f"mxe run {FIRST} forget", None)
        expect(work, "and stays away", f"mxe run {FIRST}", None)

    for uid, step in [(0, install), (1000, keep), (1000, again), (0, other_account), (1000, forget)]:
        print("==", step.__name__, flush=True)
        machine.use(uid, step)
    if failures:
        raise SystemExit(f"{len(failures)} failed")


if __name__ == "__main__":
    main()
