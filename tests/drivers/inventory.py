#!/usr/bin/env python3
"""Exercise the inventory ABI with two identical PCI devices and synthetic ACPI."""
import argparse
import json
import os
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
from guest_probe import build_probe
from run import check, guest_diagnostics


def run(args, work):
    base = args.base.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    obj = work / "probe.o"
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", REPO / "include", "-c", HERE / "inventory.c",
                    "-o", obj], check=True)
    subprocess.run(["llvm-ar", "rcs", work / "libinventory.a", obj], check=True)
    flags = os.environ.get("RUSTFLAGS")
    try:
        os.environ["RUSTFLAGS"] = f"{flags or ''} -Lnative={work}"
        probe = build_probe(work, base / "buildsystem/anyelf", HERE / "inventory.rs", "devprobe")
    finally:
        if flags is None:
            del os.environ["RUSTFLAGS"]
        else:
            os.environ["RUSTFLAGS"] = flags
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
    # Standard ID and vendor ID with PNP0C0B in its compatible list.
    # No fan control or TPM commands are issued.
    fans = [
        b'FAN0\x08_HID\x0dPNP0C0B\0\x08_FST\x12\x07\x03\x00\x00\x0b\x34\x12',
        b'FAN1\x08_HID\x0dVEND0002\0\x08_CID\x12\x07\x01\x0c\x41\xd0\x0c\x0b'
        b'\x08_FST\x12\x05\x03\x00\x00\x00',
        # The absent fan has a distinct 3000 rpm reading. Neither unknown
        # speed below may be silently replaced by its reading.
        b'FAN2\x08_HID\x0dPNP0C0B\0\x08_STA\x00'
        b'\x08_FST\x12\x07\x03\x00\x00\x0b\xb8\x0b',
        b'FAN3\x08_HID\x0dPNP0C0B\0',
        b'FAN4\x08_HID\x0dPNP0C0B\0\x08_FST\x12\x09\x03\x00\x00\x0c\xff\xff\xff\xff',
    ]
    (work / "fan").write_bytes(b''.join(
        b'\x5b\x82' + bytes([1 + len(body)]) + body for body in fans))
    extra = ["-acpitable", f"sig=SSDT,data={work}/fan"]
    markers = [b"PASS FAN"]
    if not args.fans_only:
        (work / "tpm").write_bytes(bytes(12) + bytes([7]) + bytes(15))
        extra += ["-device", "pci-testdev,addr=10", "-device", "pci-testdev,addr=11",
                  "-device", "qemu-xhci", "-device", "usb-kbd",
                  "-device", "pci-ohci,id=ohci", "-chardev", "null,id=serialusb",
                  "-device", "usb-serial,bus=ohci.0,chardev=serialusb,always-plugged=on",
                  "-acpitable", f"sig=TPM2,rev=4,data={work}/tpm"]
        markers += [b"PASS PCI", b"PASS USB", b"PASS PCI EXTENDED", b"PASS USB EXTENDED", b"PASS TPM"]
    args.adjust_qemu = lambda cmd: cmd + extra
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, disk, fresh=True, cpus=2) as guest:
        data = guest.command("devprobe", 30)
        for marker in markers:
            if marker not in data.splitlines():
                raise RuntimeError(f"Missing {marker!r} in guest output")
            print(marker.decode())
        output = guest.command("sysinfo --sensors", 30)
        fans = [line for line in output.splitlines() if line.startswith(b"Fan ")]
        check(fans == [b"Fan 1: 4660 rpm", b"Fan 2: 0 rpm", b"Fan 3: speed unavailable",
                       b"Fan 4: speed unavailable"], f"Unexpected fan readings {fans!r}")
        print("PASS sysinfo", fans)
    diagnostics = guest_diagnostics(guest.log.read_bytes())
    check(not diagnostics, f"Guest diagnostics {diagnostics!r}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--fans-only", action="store_true", help="add only the fan SSDT to the guest")
    cli.add_argument("--nvme", action="store_true")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    kernel = cli.add_mutually_exclusive_group()
    kernel.add_argument("--kernel", type=Path, help="Optional flat test kernel for this baseline")
    kernel.add_argument("--esp", type=Path, help="Optional test kernel ESP for this baseline")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    with tempfile.TemporaryDirectory() as tmp:
        run(cli.parse_args(), Path(tmp))
