#!/usr/bin/env python3
"""Check native ARM64 MXE in the stock desktop. See docs/arm64/mxe.md."""
import argparse
from pathlib import Path
import re
import shutil
import sys
import tempfile

# Share the offline ARM64 snapshot, sign-in and Terminal automation.
sys.path.insert(0, str(Path(__file__).resolve().parent / "wxe-arm64"))
import image


def exercise(guest, full, metal):
    image.sign_in(guest)
    out = guest.command("mxe-check", 120, expected_status=42)
    if out.count(b"spawn: '/System/mxe/bin/mxe-host'") != 6:
        raise RuntimeError("expected six native Mach-O launches")
    print("PASS six native Mach-O cases", flush=True)
    if metal:
        for arguments, success in (("pipelines 2", rb"pipelines: 2 of 2 threads right, 0 failures"),
                                   ("metal /System/mxe/tests/demo.metallib", rb"[1-9]\d* checks, 0 failures")):
            out = guest.command(f"mxe run /System/mxe/tests/{arguments}", 360, expected_status=0)
            if b"spawn: '/System/mxe/bin/mxe-host'" not in out or not re.search(success, out):
                raise RuntimeError(f"missing Metal result for {arguments}")
            print(f"PASS {arguments} via mxe run", flush=True)
    if not full:
        return
    for name in ("pages", "foundation", "appkit"):
        # The CLI supplies the desktop connection. Launching the host directly
        # would let AppKit pass its own window checks without a visible window.
        out = guest.command(f"mxe run /System/mxe/tests/{name}-arm64", 180)
        if b"spawn: '/System/mxe/bin/mxe-host'" not in out:
            raise RuntimeError(f"missing native MXE host for {name}")
        if name == "appkit":
            owner = re.search(rb"spawn: '/System/bin/mxe' -> T(\d+) ", out)
            if not owner or not re.search(rb"first_present tid=" + owner[1] + rb" win=\d+ size=320x100\b", out):
                raise RuntimeError("no AppKit window presented by this MXE process")
        print(f"PASS {name} via mxe run", flush=True)


def main():
    build = Path("build/arm64")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--kernel", type=Path, default=build / "kernel.elf")
    cli.add_argument("--image", type=Path, default=build / "anyos-mxe.img")
    cli.add_argument("--log", type=Path, help="retain the guest serial log")
    cli.add_argument("--full", action="store_true", help="also check memory pages, Foundation and AppKit")
    cli.add_argument("--metal", action="store_true", help="run both Mach-O Metal tests on a prepared disk")
    args = cli.parse_args()
    with tempfile.TemporaryDirectory(prefix="native-mxe-") as tmp:
        work = Path(tmp)
        (work / "test.img").symlink_to(args.image.resolve(strict=True))
        try:
            # LSE and LRCPC are both required by native Mach-O programs.
            image.check(work, args.kernel, lambda guest: exercise(guest, args.full, args.metal), cpu="max", memory="2G")
        finally:
            if args.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", args.log)


if __name__ == "__main__":
    main()
