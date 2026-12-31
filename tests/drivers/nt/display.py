#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Start an unmodified Windows display driver on a second card in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/display.py --driver viogpudo.sys --kernel KERNEL.elf --output DIR

The desktop stays on QEMU's own card. The driver, viogpudo.sys of virtio-win,
gets a VirtIO GPU beside it. It must start on an order for this start, and must
not start without one or with an order for another file. A virtual card proves
nothing about a real one.
"""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "tests/compat"))
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

INF = r"""[Version]
Signature="$Windows NT$"
Class=Display
ClassGuid={4d36e968-e325-11ce-bfc1-08002be10318}
Provider="Test"
DriverVer=01/01/2026,1.0.0.0
[Manufacturer]
"Test"=Models,NTamd64
[Models.NTamd64]
"VirtIO GPU"=Display,PCI\VEN_1AF4&DEV_1050
[Display.NT]
CopyFiles=Files
AddReg=Settings
[Files]
viogpudo.sys
[Settings]
HKR,,HWCursor,0x00010001,0
HKR,,FlexResolution,0x00010001,1
HKR,,UsePhysicalMemory,0x00010001,0
HKR,,UsePresentProgress,0x00010001,0
[Display.NT.Services]
AddService=VioGpuDod,0x2,Service
[Service]
ServiceType=1
StartType=3
ErrorControl=0
ServiceBinary=%12%\viogpudo.sys
"""
STARTED = b"NT display: started, 1 pictures, 1 outputs"
CASES = {
    "order": ([STARTED, b"NT display: output 0 "], [b"NT driver: exception", b"abandon"]),
    "none": ([], [b"NT driver VioGpuDod: loaded"]),
    "other": ([b"driver file is not the one that was ordered"], [b"NT driver VioGpuDod: loaded"]),
}


class Guest(linux_gui.Guest):
    def open_terminal(self):
        """Not needed, the serial log has the results."""


linux_gui.Guest = Guest


def run(case, args, base, kernel):
    work = args.output / case
    work.mkdir(parents=True, exist_ok=True)
    disk = work / "vm.qcow2"
    disk.unlink(missing_ok=True)
    (work / "viogpudo.inf").write_text(INF)
    folder = "/System/Drivers/nt/1af4-1050/"
    files = [(work / "viogpudo.inf", folder + "viogpudo.inf"), (args.driver, folder + "viogpudo.sys"),
             (kernel, "/System/kernel.bin")]
    digest = hashlib.sha256(args.driver.read_bytes()).hexdigest()
    if case != "none":
        order = work / "nt.display"
        order.write_text(f"00:08.0 1af4:1050 1100:1af4 01 {digest if case == 'order' else '0' * 64}\n")
        files.append((order, "/System/Drivers/nt.display"))
    overlay(base, disk, files)
    inject_esp_kernel(base / DISK, disk, kernel)
    boot = argparse.Namespace(output=work, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: c + ["-device", "virtio-gpu-pci,id=second,addr=8"])
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"WDDM/{case}"
    wanted, unwanted = CASES[case]
    try:
        with linux_gui.boot(boot, disk) as guest:
            for text in wanted:
                guest.wait(text, 30)
            guest.screenshot("desktop")
    finally:
        disk.unlink(missing_ok=True)
        log = (work / "verify.log").read_bytes()
        for line in log.splitlines():
            if b"NT d" in line:
                print("  ", line.decode(errors="replace"))
    for text in unwanted:
        linux_gui.check(text not in log, f"{case}: unexpected {text.decode()}")
    print("PASS", case, flush=True)


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--driver", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/clean")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("cases", nargs="*", default=list(CASES), metavar="CASE", help=", ".join(CASES))
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    for case in args.cases:
        run(case, args, args.base.resolve(strict=True), flat)


if __name__ == "__main__":
    main()
