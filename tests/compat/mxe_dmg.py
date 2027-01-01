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
from mac_package import FILE, FOLDER as DIR, package
from overlay_files import inject_esp_kernel
from run import check

FOLDER = "/Users/Shared/mxe"
WORK = "/Users/root/Library/Caches/org.anyos.mxe/work"
MAKER = "/Library/Application Support/Example Maker"
# What the package of this test wants, and the rights that `stat` shows then:
# in an open folder nobody deletes the files of others, and nobody changes a program.
SHARED = [("Example Maker", DIR | 0o755, b"", "0xFB11"), ("Example Maker/open", DIR | 0o777, b"", "0xFFBB"),
          ("Example Maker/open/tool", FILE | 0o777, b"#!/bin/sh\n", "0x8311"), ("Example Maker/open/note", FILE | 0o666, b"x", "0x8333"),
          ("Example Maker/library", FILE | 0o666, bytes.fromhex("cffaedfe") + bytes(60), "0x8311")]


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
    own = "Example Package"
    images[own] = args.output.resolve() / "example.pkg"
    trees = dict(item.split("=", 1) for item in args.tree)
    base = args.base.resolve(strict=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    program = (args.tests / "access").read_bytes()
    package(images[own], own, program, [item[:3] for item in SHARED])
    conflict = "MXECollision"
    original = f"/Applications/{conflict}.app"
    alternate = f"/Applications/{conflict} (Mac).app"
    package(args.output / "collision.pkg", conflict, program, [])
    package(args.output / "anonymous.pkg", "MXENoID", program, [], with_identifier=False)
    native = args.output / "native.conf"
    native.write_text(f"id=org.example.native\nname={conflict}\nexec=Native\n")
    files = [(args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"),
             (args.command.resolve(strict=True), "/System/bin/mxe"),
             (native, f"{original}/Info.conf"),
             (native, f"{alternate}/Info.conf"),
             (native, "/Applications/MXENoID (Mac).app/Info.conf"),
             (args.output / "anonymous.pkg", f"{FOLDER}/anonymous.pkg"),
             (args.output / "collision.pkg", f"{FOLDER}/collision.pkg"),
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
        for path, _, _, mode in SHARED:
            step(guest, f"stat /Library/Application Support/{path}", f"Mode: {mode} ")
        # A native namesake must survive. Updates keep the chosen path even
        # when the original name becomes available again.
        install = f"mxe install {FOLDER}/collision.pkg"
        step(guest, install, "already in use", 1)
        step(guest, f'cat "{alternate}/Info.conf"', "id=org.example.native")
        guest.command(f'mv "{alternate}" {FOLDER}/reserved.app', expected_status=0)
        step(guest, install, f"Installed {alternate}")
        step(guest, f'cat "{alternate}/Info.conf"', f"name={conflict} (Mac)")
        step(guest, f"cat {original}/Info.conf", "id=org.example.native")
        guest.command(f"mv {original} {FOLDER}/native.app", expected_status=0)
        step(guest, install, f"Installed {alternate}")
        listing = step(guest, "ls -1 /Applications", f"{conflict} (Mac).app")
        check(not any(f"{conflict}.app" in line for line in listing), "update created a second bundle")
        step(guest, f'mxe uninstall "{alternate}"', f"Removed {alternate}")
        step(guest, f'mxe open "{alternate}"', "is not an application installed by MXE", 1)
        step(guest, f"cat {FOLDER}/native.app/Info.conf", "id=org.example.native")
        # Empty identifiers cannot establish that two bundles are the same.
        anonymous = f"mxe install {FOLDER}/anonymous.pkg"
        step(guest, anonymous, "Installed /Applications/MXENoID.app")
        guest.command(f'mv "/Applications/MXENoID (Mac).app" {FOLDER}/reserved-noid.app', expected_status=0)
        step(guest, anonymous, "has no bundle identifier", 1)
        listing = step(guest, "ls -1 /Applications", "MXENoID.app")
        check(not any("MXENoID (Mac)" in line for line in listing), "duplicate without identifier")
        step(guest, "mxe uninstall MXENoID", "Removed /Applications/MXENoID.app")
        # Again: replaces the first installation.
        step(guest, f"mxe install {FOLDER}/0{Path(next(iter(images.values()))).suffix}", "Installed")
        guest.screenshot("installed")
        for name in images:
            step(guest, f'mxe uninstall "{name}"', f"Removed /Applications/{name}.app")
            step(guest, f'mxe open "{name}"', "is not an application installed by MXE", 1)
        # Only the output of ls: the kernel log names the hidden folders too.
        listing = step(guest, "ls -la /Applications", "Terminal.app")
        check(not any(".mxe-" in line for line in listing), "a hidden folder was left behind")
        check(not any(conflict in line for line in listing), "uninstall left a collision bundle behind")
        listing = step(guest, f"ls -la {WORK}", "")
        check(not any("package-" in line for line in listing), "an unpacked package was left behind")
    check(not failures, f"failed: {', '.join(failures)}")


if __name__ == "__main__":
    main()
