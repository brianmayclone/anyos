#!/usr/bin/env python3
"""Runs the test programs of tests/mxe for ARM64 as processes of anyOS. Their
code and that of the frameworks goes through the translator."""
import os
from pathlib import Path
import subprocess

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/arm64")
from common_base import DISK, ROOT, overlay
import guest_files
from linux_gui import boot, check, parser
from mxe_guest import output, result
from overlay_files import inject_esp_kernel

TESTS = "cxx objc dispatch foundation graphics text appkit nib documents table image editor panel layout layers network remote curl share fork sound signals faults exceptions more langinfo arrays matrices video film encode service xmltree xpc watch events ports zones quick limit surfaces places arrange shapes pieces undo libs refusals confined".split()
PLACE = "/Users/Shared/mxe-arm64"
CACHE = "/Users/root/Library/Caches/org.anyos.mxe"
WORDS = {"confined": " /Users/Shared/confined"}  # more on the command line


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable with the translator")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--root", type=Path, required=True, help="libraries that libraries.py built with MXE_ARCH=arm64")
    cli.add_argument("--tests", type=Path, required=True, help="programs that it built with --test")
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--online", action="store_true", help="with the internet, for names of other computers")
    cli.add_argument("only", nargs="*", help="names of tests")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    overlay(base, disk, [
        (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"),
        *((p.resolve(), f"/System/mxe/root-arm64/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file()),
        *((args.tests / name).resolve(strict=True) and ((args.tests / name).resolve(), f"{PLACE}/{name}") for name in (*TESTS, "libcxx-test.dylib", "slow-test.dylib", "broken-test.dylib", "first-test.dylib", "later-test.dylib", "twice-test.dylib", "plugin/twice-test.dylib", "plugin-test.dylib"))])
    if args.kernel:
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    args.audio_capture = args.output / "sound.wav"
    names, errors = args.only or TESTS, {}
    args.persistent_overlay = True  # The results are read from the disk afterwards.
    with boot(args, disk, fresh=True, online=args.online) as guest:
        guest.enter("export MXE_KEEP=1")  # has no effect
        for name in names:
            # The kernel logs every signal, which takes long.
            errors[name] = output(guest, f"mxe run {PLACE}/{name}{WORDS.get(name, '')}", f"{PLACE}/{name}.txt", 180)
        # Once more: translated code stays in memory, no file of an earlier start is there.
        for name in names[:3]:
            errors[name] = errors[name] or output(guest, f"mxe run {PLACE}/{name}{WORDS.get(name, '')}", f"{PLACE}/{name}.txt", 180)
        output(guest, f"ls -la {CACHE}", f"{PLACE}/kept.txt", 60)
        guest.command("sync", 60)
    texts, failed = guest_files.read(disk, [f"{PLACE}/{name}.txt" for name in (*names, "kept")]), []
    for name in names:
        good, shown = result(texts, f"{PLACE}/{name}.txt", errors[name])
        print("PASS" if good else "FAIL", name, shown, flush=True)
        if not good:
            failed.append(name)
    kept = texts.get(f"{PLACE}/kept.txt")
    check(kept is not None, "no list of the folder for the caches")
    check(b".a64" not in kept and b".code" not in kept, f"translated code in a file: {kept!r}")
    print("PASS translated code stays in memory", flush=True)
    check(not failed, f"failed: {', '.join(failed)}")


if __name__ == "__main__":
    main()
