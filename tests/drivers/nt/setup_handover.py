#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""A Windows program gives a graphics package to newdev.dll in a VM. Device Manager must show it.

    python3 tests/drivers/nt/setup_handover.py --package viogpudo/w11/amd64 --base BASE --output DIR

Both widths run the calls that are refused, then the 64-bit one hands the INF
over. Look at the picture for the text of the window. Nothing is installed.
"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from package import REPO, STORE, Second
import linux_gui
from common_base import overlay

PUBLIC = "/System/var/wxe/drive_c/Users/Public/"
WINDOW = rb"spawn: '/Applications/Device Manager.app[\s\S]{0,4000}?first_present tid="


def programs(work, anyelf):
    subprocess.run(["cargo", "build", "--release", "--target", "x86_64-anyos-user.json", "--target-dir",
                    REPO / "build/user-check", "-Zbuild-std=core,alloc,compiler_builtins",
                    "-Zbuild-std-features=compiler-builtins-mem", "-p", "wxe", "-p", "devicemanager"],
                   check=True, cwd=REPO, env={**os.environ, "RUSTFLAGS": "-Awarnings", "ANYOS_VERSION": "0.7"})
    out = {}
    for name in ("wxe", "devicemanager"):
        out[name] = work / name
        elf = REPO / f"build/user-check/x86_64-anyos-user/release/{name}.elf"
        subprocess.run([anyelf, "bin", elf, out[name]], check=True)
    return out


def run(args, work):
    base = args.base.resolve(strict=True)
    built = programs(work, base / "buildsystem/anyelf")
    app = REPO / "apps/devicemanager/Info.conf"
    subprocess.run(["bash", REPO / "tests/compat/build-pe-driver-install.sh", work / "di32.exe", work / "di64.exe"],
                   check=True)
    files = [(built["wxe"], "/System/bin/wxe"), (built["devicemanager"], "/Applications/Device Manager.app/Device Manager"),
             (app, "/Applications/Device Manager.app/Info.conf")]
    files += [(work / name, PUBLIC + name) for name in ("di32.exe", "di64.exe")]
    files += [(p, PUBLIC + "gfx/" + p.name) for p in sorted(args.package.iterdir()) if p.suffix != ".pdb"]
    disk = work / "vm.qcow2"
    overlay(base, disk, files)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Setup"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: c + ["-device", "virtio-gpu-pci,id=second,addr=8"])
    linux_gui.Guest = Second
    with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
        for name in ("di64.exe", "di32.exe")[:args.widths]:
            guest.command(f"wxe run {PUBLIC}{name}", 180, expected_status=0)
            print("PASS refused calls:", name, flush=True)
        guest.command(f"wxe run {PUBLIC}di64.exe open", 60, expected_status=0)
        try:
            guest.wait(WINDOW, 60)
        finally:
            guest.screenshot("handover")
        print("PASS Device Manager opened", flush=True)
        guest.command(f"ls {STORE}", 20, expected_status=2)
        print("PASS nothing was installed without the user", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--widths", type=int, choices=(1, 2), default=2,
                     help="1 leaves out the 32-bit program, for a base whose kernel does not know newdev.dll")
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
