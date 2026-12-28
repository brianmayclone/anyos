#!/usr/bin/env python3
"""The translation that MXE keeps of installed ARM64 programs: two accounts,
files that somebody has changed, and a computer that loses its power."""
import os
from pathlib import Path
import re
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/kept code")
from common_base import ROOT, overlay
from linux_gui import parser
from lxe_shared_install import Machine
from mac_package import package

BIN, SHARED, APP = "/System/bin/", "/Users/Shared/kept", "/Applications/Example.app/Contents/MacOS/Example"
CACHES = "Library/Caches/org.anyos.mxe"


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable with the translator")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--root", type=Path, required=True, help="libraries that libraries.py built with MXE_ARCH=arm64")
    cli.add_argument("--program", type=Path, required=True, help="tests/mxe/objc for ARM64")
    cli.add_argument("--probe", type=Path, required=True, help="static Linux program of tests/mxe/codekey.c")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--short", action="store_true", help="only the first step, as root")
    args = cli.parse_args()
    libraries = args.root.resolve(strict=True)
    args.root = args.output.resolve()
    args.root.mkdir(parents=True)
    package(args.root / "app.pkg", "Example", args.program.read_bytes(), [])
    (args.root / "other.txt").write_text("not a translation\n" * 1000)
    disk = args.root / "kept.qcow2"
    overlay(args.base.resolve(strict=True), disk, [
        (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), BIN + "mxe"),
        *((p.resolve(), f"/System/mxe/root-arm64/{p.relative_to(libraries)}") for p in sorted(libraries.rglob("*")) if p.is_file()),
        (args.program.resolve(), f"{SHARED}/program"), (args.probe.resolve(strict=True), f"{SHARED}/codekey"),
        (args.root / "app.pkg", f"{SHARED}/app.pkg"), (args.root / "other.txt", f"{SHARED}/other.txt")])
    machine, failures, first = Machine(args, disk), [], {}

    def expect(good, what, seen=b""):
        print("PASS" if good else "FAIL", what, flush=True)
        if not good:
            print(seen[-800:].decode(errors="replace"), flush=True)
            failures.append(what)

    def start(work, program=APP):
        """Pieces of code that it took over, and those that it translated."""
        out = work.guest.command(f"mxe run {program}", timeout=180)
        counts = re.findall(rb"(\d+) pieces of code reused, (\d+) translated", out)
        # It counts only if it keeps something.
        good = b" 0 failures" in out and bool(counts) == (program == APP)
        if not good:
            expect(False, f"{program} runs", out)
        return tuple(map(int, counts[-1])) if counts else (0, 0)

    def home(work):
        if work.uid == 0:
            return "/Users/root"
        out = work.guest.command(BIN + "ls /Users")
        for name in re.findall(rb"[a-z][a-z0-9_-]+", out.split(b"/Users", 1)[-1]):
            found = f"/Users/{name.decode()}"
            guest = work.guest
            guest.offset = guest.log.stat().st_size
            guest.enter(f"{BIN}stat {found}")
            if re.search(rb"Uid: %d\b" % work.uid, guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)):
                return found
        raise SystemExit("no home folder")

    def kept(work):
        """Files with translations."""
        guest = work.guest
        guest.offset = guest.log.stat().st_size
        guest.enter(f"{BIN}ls {home(work)}/{CACHES}")
        out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 60)
        return [f"{home(work)}/{CACHES}/{name.decode()}" for name in sorted(set(re.findall(rb"[0-9a-f]{16}\.(?:code|a64)", out)))]

    def debug(work):
        work.guest.enter("export MXE_DEBUG=1")

    def root(work):
        debug(work)
        guest = work.guest
        guest.command(f"mxe install {SHARED}/app.pkg", timeout=180)
        a, b = start(work, f"{SHARED}/program"), start(work, f"{SHARED}/program")
        expect(a == b == (0, 0) and not kept(work), "nothing is kept of a program that is not installed")
        guest.command(f"{BIN}cp {SHARED}/other.txt {home(work)}/{CACHES}/0123456789abcdef.a64")
        a, b = start(work), start(work)
        first[0] = a[1]
        files = kept(work)
        expect(a[1] > 1000 and b[1] < a[1] // 10 and b[0] > a[1], f"the second start takes over the translation: {a} {b}")
        expect(len(files) == 1 and files[0].endswith(".code"), f"one file, and that of an earlier version is gone: {files}")
        guest.command(f"{BIN}cp {files[0]} {SHARED}/of-root")
        guest.command(f"{BIN}chmod 0xF11 {SHARED}/of-root")
        guest.offset = guest.log.stat().st_size
        guest.enter(f"lxe run {SHARED}/codekey 25 &")
        guest.wait(rb"CODEKEY starts", 60)
        mark = guest.offset
        for _ in range(3):
            # Not `command`: the end of the other program would count for this one.
            guest.offset = guest.log.stat().st_size
            guest.enter(f"mxe run {APP}")
            ran = guest.wait(rb"\d+ pieces of code reused, \d+ translated", 120)
            expect(b" 0 failures" in ran, "it runs while the other one looks for the key", ran)
            time.sleep(2)
        guest.offset = mark
        out = guest.wait(rb"CODEKEY refused \d+ got \d+\.", 90)
        refused, got = map(int, re.findall(rb"CODEKEY refused (\d+) got (\d+)\.", out)[-1])
        expect(refused > 0 and got == 0, f"another program of the user gets no key: refused {refused}, got {got}", out)
        guest.command(BIN + "sync")

    def account(work):
        debug(work)
        guest = work.guest
        a, b = start(work), start(work)
        expect(a[1] > first[0] // 2 and b[1] < a[1] // 10, f"another account has its own: {a} {b}")
        [file] = kept(work)
        for what, command in (("of another account", f"cp {SHARED}/of-root {file}"), ("without a translation", f"cp {SHARED}/other.txt {file}"),
                              ("that was cut off", f"dd if={file} of={file}.part bs=1000 count=700")):
            guest.command(BIN + command)
            if "part" in command:
                guest.command(f"{BIN}mv {file}.part {file}")
            c, d = start(work), start(work)
            expect(c[1] > first[0] // 10 and d[1] < first[0] // 10, f"a file {what} is not used, and replaced: {c} {d}")
        guest.command(BIN + "sync")

    def after_restart(work):
        debug(work)
        a = start(work)
        expect(a[1] < first[0] // 10, f"taken over after a restart of the computer: {a}")

    def lose_power(seconds):
        # The computer stops at the end of a step without a warning.
        def step(work):
            debug(work)
            work.guest.command(f"{BIN}rm {kept(work)[0]}")
            work.guest.command(BIN + "sync")
            work.guest.enter(f"mxe run {APP}")
            time.sleep(seconds)
        return step

    def after_power(seconds):
        def step(work):
            debug(work)
            a, b, c = start(work), start(work), start(work)
            expect(c[1] < first[0] // 10, f"works after losing power {seconds} s after the start: {a} {b} {c}")
            work.guest.command(BIN + "sync")
        return step

    steps = [(0, root), (1000, account), (0, after_restart)]
    for seconds in (1, 2.5, 4):
        steps += [(0, lose_power(seconds)), (0, after_power(seconds))]
    for uid, step in steps[:1] if args.short else steps:
        print("==", step.__qualname__.split(".")[-3 if step.__name__ == "step" else -1], time.strftime("%T"), flush=True)
        machine.use(uid, step)
    if failures:
        raise SystemExit(f"{len(failures)} failed")
    print("ALL GREEN", flush=True)


if __name__ == "__main__":
    main()
