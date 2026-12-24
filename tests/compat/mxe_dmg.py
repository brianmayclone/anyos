#!/usr/bin/env python3
"""Install macOS applications from disk images and packages in an anyOS guest.

Each --dmg is a local .dmg or .pkg with one application. `--tree NAME=COUNT:HASH`
is the output of `mxe-host access tree` for the same bundle, unpacked on the
development machine.
"""
from pathlib import Path
import re
import subprocess

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check

FOLDER = "/Users/Shared/mxe"


def main():
    cli = parser()
    cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
    cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
    cli.add_argument("--tests", type=Path, required=True, help="output directory of tests/mxe/build.sh")
    cli.add_argument("--base", type=Path, default=ROOT / "current", help="published LXE baseline")
    cli.add_argument("--dmg", action="append", required=True, metavar="NAME=FILE")
    cli.add_argument("--tree", action="append", default=[], metavar="NAME=COUNT:HASH")
    cli.add_argument("--refused", action="append", default=[], type=Path, help="package without an application")
    args = cli.parse_args()
    images = dict(item.split("=", 1) for item in args.dmg)
    trees = dict(item.split("=", 1) for item in args.tree)
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    files = [(args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"),
             (args.command.resolve(strict=True), "/System/bin/mxe"),
             ((args.tests / "access").resolve(strict=True), f"{FOLDER}/access")]
    for n, file in enumerate(images.values()):
        files.append((Path(file).resolve(strict=True), f"{FOLDER}/{n}{Path(file).suffix}"))
    for n, file in enumerate(args.refused):
        files.append((file.resolve(strict=True), f"{FOLDER}/none{n}{file.suffix}"))
    # One changed byte in the data must stop the installation.
    first = Path(next(iter(images.values()))).suffix
    damaged = bytearray(Path(next(iter(images.values()))).read_bytes())
    damaged[len(damaged) // 3] ^= 0x10
    bad = args.output / f"damaged{first}"
    bad.write_bytes(damaged)
    files.append((bad, f"{FOLDER}/damaged{first}"))
    disk = args.output / "test.qcow2"
    overlay(base, disk, files)
    if args.kernel:
        flat = args.output / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    failures = []

    def step(guest, command, wanted, status=0):
        start = guest.log.stat().st_size
        try:
            text = guest.command(command, 120, expected_status=status).decode(errors="replace")
        except (RuntimeError, TimeoutError) as error:
            text = f"{guest.log.read_bytes()[start:].decode(errors='replace')}\n{error}"
            wanted = None
        lines = [line.strip() for line in text.splitlines() if not re.match(r"\s*\[\d", line)]
        good = wanted is not None and any(wanted in line for line in lines)
        print("PASS" if good else "FAIL", command, "" if good else lines[-12:], flush=True)
        if not good:
            failures.append(command)
        return lines

    with boot(args, disk, fresh=True) as guest:
        step(guest, f"mxe install {FOLDER}/damaged{first}", " is damaged", 1)
        for n, file in enumerate(args.refused):
            step(guest, f"mxe install {FOLDER}/none{n}{file.suffix}", "contains no application", 1)
        for n, (name, file) in enumerate(images.items()):
            path = f"/Applications/{name}.app"
            step(guest, f"mxe install {FOLDER}/{n}{Path(file).suffix}", f"Installed {path}")
            if name in trees:
                count, value = trees[name].split(":")
                step(guest, f'mxe run {FOLDER}/access tree "{path}"', f"tree {count} {value}")
            step(guest, "mxe list", name)
        # Again: replaces the first installation.
        step(guest, f"mxe install {FOLDER}/0{Path(next(iter(images.values()))).suffix}", "Installed")
        guest.screenshot("installed")
        for name in images:
            step(guest, f'mxe uninstall "{name}"', f"Removed /Applications/{name}.app")
            step(guest, f'mxe open "{name}"', "is not an application installed by MXE", 1)
        # Only the output of ls: the kernel log names the hidden folders too.
        listing = step(guest, "ls -la /Applications", "Terminal.app")
        check(not any(".mxe-" in line for line in listing), "a hidden folder was left behind")
        listing = step(guest, "ls -la /tmp", "")
        check(not any(".mxe-package" in line for line in listing), "an unpacked package was left behind")
    check(not failures, f"failed: {', '.join(failures)}")


if __name__ == "__main__":
    main()
