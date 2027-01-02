#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Store, test-request and remove a graphics package in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/package.py --package viogpudo/w11/amd64 --base BASE --output DIR

The folder comes unchanged from virtio-win. The card is a second one, so the
desktop stays where it is: the test looks at what driverctl accepts, what it
stores and what it asks the kernel for. `live.py` moves the desktop.
"""
import argparse
import hashlib
import os
from pathlib import Path
import sys
import tempfile

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "tests/compat"))
import linux_gui
from run import Guest
from common_base import overlay
from guest_probe import build_probe

AT = "00:08.0"
STORE = "/System/Drivers/nt/1af4-1050"
REQUEST = "/System/Drivers/nt.display"


class Second(Guest):
    """The second card has no driver, so Settings asks about it before the desktop appears."""
    dialog_height = 451

    def open_terminal(self):
        self.wait(rb"first_present tid=[\s\S]{0,256}?\bsize=560x%d\b" % self.dialog_height, 60)
        self.key("esc")
        super().open_terminal()


def run(args, work):
    base = args.base.resolve(strict=True)
    tool = build_probe(work, base / "buildsystem/anyelf", REPO / "bin/driverctl/src/main.rs", "driverctl",
                       libraries=("libdevices", "libinf", "libwindrivers"))
    package = sorted(p for p in args.package.iterdir() if p.is_file() and p.suffix != ".pdb")
    driver = next(p for p in package if p.suffix == ".sys")
    broken = bytearray(driver.read_bytes())
    broken[len(broken) // 2] ^= 1
    (work / "broken.sys").write_bytes(broken)
    files = [(tool, "/System/bin/driverctl")]
    for name, skip in (("good", ()), ("changed", (".sys",)), ("unsigned", (".cat",)), ("short", (".sys",))):
        files += [(p, f"/System/gfx/{name}/{p.name}") for p in package if p.suffix not in skip]
    files.append((work / "broken.sys", f"/System/gfx/changed/{driver.name}"))
    disk = work / "vm.qcow2"
    overlay(base, disk, files)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Paketablage"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: c + ["-device", "virtio-gpu-pci,id=second,addr=8"])
    linux_gui.Guest = Second
    inf = next(p.name for p in package if p.suffix == ".inf")
    with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
        def refused(command, why):
            out = guest.command(command, 60, expected_status=1)
            linux_gui.check(why in out, f"{command}: {out!r}")
            print("PASS refused:", command, flush=True)

        def accepted(command, text):
            out = guest.command(command, 60)
            linux_gui.check(text in out, f"{command}: {out!r}")
            print("PASS", command, flush=True)

        for name in ("changed", "unsigned"):
            refused(f"driverctl package-install {AT} /System/gfx/{name}/{inf}", b"no valid signature")
        refused(f"driverctl package-install {AT} /System/gfx/short/{inf}", b"no driver for this device")
        refused(f"driverctl package-try {AT}", b"error:")
        refused(f"driverctl package-remove {AT}", b"No package is installed")
        accepted(f"driverctl package-install {AT} /System/gfx/good/{inf}", b"Installed and in use.")
        stored = guest.command(f"ls {STORE}", 20)
        for name in (inf, driver.name, "install.conf"):
            linux_gui.check(name.lower().encode() in stored.lower(), f"{name} is not stored: {stored!r}")
        accepted(f"driverctl package-try {AT}", b"tested once")
        order = guest.command(f"cat {REQUEST}", 20)
        digest = hashlib.sha256(driver.read_bytes()).hexdigest()
        wanted = f"{AT} 1af4:1050 1100:1af4 01 {digest}".encode()
        linux_gui.check(wanted in order, f"request {order!r}, wanted {wanted!r}")
        print("PASS request names the card and the driver", flush=True)
        accepted(f"driverctl package-cancel {AT}", b"No test is planned")
        guest.command(f"cat {REQUEST}", 20, expected_status=1)
        accepted(f"driverctl package-try {AT}", b"tested once")
        accepted(f"driverctl package-remove {AT}", b"Removed")
        guest.command(f"cat {REQUEST}", 20, expected_status=1)
        guest.command(f"ls {STORE}", 20, expected_status=2)
        print("PASS removal takes the package and the request", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
