#!/usr/bin/env python3
"""Exercise the inventory ABI with two identical PCI devices and synthetic ACPI."""
import argparse
import json
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "compat"))
from common_base import ROOT, overlay
from linux_gui import boot


def run(args, work):
    base = args.base.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    obj = work / "probe.o"
    probe = work / "probe"
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", REPO / "include", "-c", HERE / "inventory.c",
                    "-o", obj], check=True)
    subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", probe], check=True)
    disk = work / "test.qcow2"
    overlay(base, disk, [(probe, "/System/bin/devprobe")])
    if args.kernel:
        from overlay_files import inject_esp_kernel
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve())
    if args.esp:
        if args.esp.stat().st_size != 33554432:
            raise ValueError("Expected a complete 32 MiB ESP")
        subprocess.run(["qemu-io", "-f", "qcow2", "-c",
                        "write -q -s " + shlex.quote(str(args.esp)) + " 1048576 33554432",
                        disk], check=True)
    # PNP0C0B fan with a static _FST of 4660 RPM. No TPM commands are issued.
    body = b'FAN0\x08_HID\x0dPNP0C0B\0\x08_FST\x12\x07\x03\x00\x00\x0b\x34\x12'
    (work / "fan").write_bytes(b'\x5b\x82' + bytes([1 + len(body)]) + body)
    (work / "tpm").write_bytes(bytes(12) + bytes([7]) + bytes(15))
    extra = ["-device", "pci-testdev,addr=10", "-device", "pci-testdev,addr=11",
             "-device", "qemu-xhci", "-device", "usb-kbd",
             "-device", "pci-ohci,id=ohci", "-chardev", "null,id=serialusb",
             "-device", "usb-serial,bus=ohci.0,chardev=serialusb,always-plugged=on",
             "-acpitable", f"sig=SSDT,data={work}/fan",
             "-acpitable", f"sig=TPM2,rev=4,data={work}/tpm"]
    wrapper = work / "qemu"
    wrapper.write_text('#!/bin/sh\nexec qemu-system-x86_64 "$@" ' + shlex.join(extra) + '\n')
    wrapper.chmod(0o700)
    args.qemu = wrapper
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, disk, fresh=True, cpus=2) as guest:
        data = guest.command("devprobe", 30)
        for marker in (b"PASS PCI", b"PASS USB", b"PASS PCI EXTENDED", b"PASS USB EXTENDED",
                       b"PASS FAN", b"PASS TPM"):
            if marker not in data.splitlines():
                raise RuntimeError(f"Missing {marker!r} in guest output")
            print(marker.decode())


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    kernel = cli.add_mutually_exclusive_group()
    kernel.add_argument("--kernel", type=Path, help="Optional flat test kernel for this baseline")
    kernel.add_argument("--esp", type=Path, help="Optional test kernel ESP for this baseline")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    with tempfile.TemporaryDirectory() as tmp:
        run(cli.parse_args(), Path(tmp))
