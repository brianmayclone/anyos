#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""System Update gets the driver of a graphics card from Microsoft in a VM.

    python3 tests/drivers/nt/windows_update.py --kernel KERNEL.elf --output DIR

Needs the network: after the first login the VM itself asks the Microsoft Update
Catalog and loads the package of the virtio graphics card, without a key or a
click. It must be stored and run at once, and again after a restart.
"""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile
import time

from package import REPO, STORE, Guest
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from setup_handover import programs


class Alone(Guest):
    """Only waits while Settings sets up the devices before the desktop appears."""
    def open_terminal(self):
        self.wait(rb"first_present tid=[\s\S]{0,256}?\bsize=560x451\b", 60)
        self.wait(b"DRIVER DONE ", 400)
        time.sleep(3)
        self.screenshot("settings")
        self.key("ret")  # Done
        super().open_terminal()


def run(args, work):
    base = args.base.resolve(strict=True)
    built = programs(work, base / "buildsystem/anyelf", ("sysupdate", "driverctl", "wxe", "settings", "svc"))
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    disk = args.output / "vm.qcow2"
    disk.unlink(missing_ok=True)
    app = built.pop("settings")
    overlay(base, disk, [(flat, "/System/kernel.bin"), (app, "/Applications/Settings.app/Settings"),
                         *((path, f"/System/bin/{name}") for name, path in built.items()),
                         *([(args.anyui, "/Libraries/libanyui.so")] if args.anyui else [])])
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Windows Update"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              persistent_overlay=True, adjust_qemu=lambda c: c + ["-device", "virtio-gpu-pci,id=second,addr=8"])
    linux_gui.Guest = Alone
    with linux_gui.boot(boot, disk, fresh=True, online=True, cpus=2) as guest:
        guest.screenshot("stored")
        guest.command(f"ls {STORE}/viogpudo.sys", 20, expected_status=0)
        linux_gui.check(b"NT display: started, 1 pictures, 1 outputs" in (args.output / "verify.log").read_bytes(),
                        "the driver does not run")
        guest.command("ls /System/Drivers/nt.display", 20, expected_status=2)
        guest.command("ls /System/Drivers/download", 20, expected_status=2)
        print("PASS loaded from Microsoft, stored and started", flush=True)
        guest.command("sync", 20)
    linux_gui.Guest = Guest
    with linux_gui.boot(boot, disk, cpus=2) as guest:
        guest.offset = 0
        guest.wait(b"NT display: started, 1 pictures, 1 outputs", 60)
        guest.screenshot("running")
        print("PASS the driver runs again after a restart", flush=True)
    disk.unlink(missing_ok=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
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
