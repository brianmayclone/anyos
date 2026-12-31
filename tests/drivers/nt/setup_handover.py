#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""A setup program installs a graphics package in a VM, without any other hand.

    python3 tests/drivers/nt/setup_handover.py --package viogpudo/w11/amd64 --kernel KERNEL.elf --output DIR

Both widths run the calls that are refused, then a changed package, then the
signed one, which must be stored. After that the driver is ordered for one test.
It must run at the next start, and Windows programs must find it in the registry.
The package comes from the vendor and is not part of anyOS.
"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from package import REPO, STORE, Guest, Second
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

PUBLIC = "/System/var/wxe/drive_c/Users/Public/"
PROBES = ("di32.exe", "di64.exe", "ds32.exe", "ds64.exe")
PROGRAMS = ("wxe", "devicemanager", "driverctl")


def programs(work, anyelf, names=PROGRAMS):
    subprocess.run(["cargo", "build", "--release", "--target", "x86_64-anyos-user.json", "--target-dir",
                    REPO / "build/user-check", "-Zbuild-std=core,alloc,compiler_builtins",
                    "-Zbuild-std-features=compiler-builtins-mem", *(word for name in names for word in ("-p", name))],
                   check=True, cwd=REPO, env={**os.environ, "RUSTFLAGS": "-Awarnings", "ANYOS_VERSION": "0.7"})
    out = {}
    for name in names:
        out[name] = work / name
        elf = REPO / f"build/user-check/x86_64-anyos-user/release/{name}.elf"
        subprocess.run([anyelf, "bin", elf, out[name]], check=True)
    return out


def run(args, work):
    base = args.base.resolve(strict=True)
    built = programs(work, base / "buildsystem/anyelf")
    app = REPO / "apps/devicemanager/Info.conf"
    subprocess.run(["bash", REPO / "tests/compat/build-pe-driver-install.sh", *(work / name for name in PROBES)],
                   check=True)
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    files = [(flat, "/System/kernel.bin"), (built["wxe"], "/System/bin/wxe"), (built["driverctl"], "/System/bin/driverctl"), (built["devicemanager"], "/Applications/Device Manager.app/Device Manager"),
             (app, "/Applications/Device Manager.app/Info.conf")]
    files += [(work / name, PUBLIC + name) for name in PROBES]
    files += [(p, PUBLIC + "gfx/" + p.name) for p in sorted(args.package.iterdir()) if p.suffix != ".pdb"]
    changed = work / "changed"
    changed.mkdir()
    for p in args.package.iterdir():
        data = bytearray(p.read_bytes())
        if p.suffix == ".sys":
            data[len(data) // 2] ^= 1
        (changed / p.name).write_bytes(data)
    files += [(p, PUBLIC + "bad/" + p.name) for p in sorted(changed.iterdir()) if p.suffix != ".pdb"]
    disk = args.output / "vm.qcow2"
    disk.unlink(missing_ok=True)
    overlay(base, disk, [*files, *([(args.anyui, "/Libraries/libanyui.so")] if args.anyui else [])])
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Setup"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None, persistent_overlay=True,
                              adjust_qemu=lambda c: c + ["-device", "virtio-gpu-pci,id=second,addr=8"])
    linux_gui.Guest = Second
    with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
        for name in ("di64.exe", "ds64.exe", "di32.exe", "ds32.exe"):
            guest.command(f"wxe run {PUBLIC}{name}", 180, expected_status=0)
            guest.command(f"wxe run {PUBLIC}{name} 2", 60, expected_status=0)
            guest.command(f"ls {STORE}", 20, expected_status=2)
            print("PASS refused calls and changed package:", name, flush=True)
            guest.command(f"wxe run {PUBLIC}{name} 1", 120, expected_status=0)
            guest.command(f"ls {STORE}/viogpudo.sys", 20, expected_status=0)
            guest.command("ls /System/Drivers/nt.display", 20, expected_status=2)
            print("PASS stored and not started:", name, flush=True)
            if name != "ds32.exe":
                guest.command("driverctl package-remove 00:08.0", 60, expected_status=0)
        guest.command("driverctl package-try 00:08.0", 60, expected_status=0)
        guest.command("sync", 20)
        guest.screenshot("stored")
    linux_gui.Guest = Guest
    with linux_gui.boot(boot, disk, cpus=2) as guest:
        guest.offset = 0
        guest.wait(b"NT display: started, 1 pictures, 1 outputs", 60)
        print("PASS the driver runs after the next start", flush=True)
        guest.command(f"wxe run {PUBLIC}di64.exe 4", 180, expected_status=0)
        guest.screenshot("running")
        print("PASS Windows programs find the package", flush=True)
    disk.unlink(missing_ok=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
