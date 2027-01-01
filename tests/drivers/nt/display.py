#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Start an unmodified Windows display driver on a second card in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/display.py --driver viogpudo.sys --kernel KERNEL.elf --output DIR

The desktop stays on QEMU's own card. The driver, viogpudo.sys of virtio-win,
gets a VirtIO GPU beside it. It must start on an order for this start, and must
not start without one or with an order for another file. A virtual card proves
nothing about a real one.

The case "register" loads the driver of a card maker, given with --driver, on the
same card. It only shows whether the driver starts and registers. The driver
file stays unchanged and must not get into the repository or an image.
"""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import time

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
    "order": ([STARTED, b"NT display: output 0 ", b"NT display: test picture "], [b"NT driver: exception", b"abandon"]),
    "second": ([STARTED, b"NT display: output 0 ", b"handed over, moved by 64"], [b"NT driver: exception", b"abandon"]),
    "none": ([], [b"NT driver VioGpuDod: loaded"]),
    "register": ([b"NT display: 3D driver registered"], []),
    "other": ([b"driver file is not the one that was ordered"], [b"NT driver VioGpuDod: loaded"]),
}


def compare(guest, picture, moved=0):
    """Every point of the picture at the monitor of the second card"""
    for _ in range(20):
        picture.unlink(missing_ok=True)
        guest.send(f"screendump {picture} second")
        time.sleep(1)
        if not picture.exists():
            continue
        head, size, _, points = picture.read_bytes().split(b"\n", 3)
        width, height = map(int, size.split())
        wanted = b"".join(bytes(((x ^ y) & 255, y & 255, x & 255)) for y in range(height) for x in range(moved, width + moved))
        if points == wanted:
            print(f"   {width}x{height}: all {width * height} points right")
            return
    linux_gui.check(False, f"the picture at the second card is wrong, see {picture}")


class Guest(linux_gui.Guest):
    def open_terminal(self):
        """Not needed, the serial log has the results."""


def package(work, driver, digest, trace=False):
    """Files of the driver for the second card, and the order to start it"""
    name = driver.name
    about = work / "viogpudo.inf"
    about.write_text(INF.replace("viogpudo.sys", name))
    if trace:
        about = work / "driver.conf"
        about.write_text(f"service=VioGpuDod\nimage={name}\nclass=display\nmatch=1AF4:1050\ntrace=6\n")
    folder = "/System/Drivers/nt/1af4-1050/"
    files = [(about, folder + about.name), (driver, folder + name)]
    if digest:
        order = work / "nt.display"
        order.write_text(f"00:08.0 1af4:1050 1100:1af4 01 {digest}\n")
        files.append((order, "/System/Drivers/nt.display"))
    return files


CARD = ["-device", "virtio-gpu-pci,id=second,addr=8"]


def run(case, args, base, kernel):
    work = args.output / case
    work.mkdir(parents=True, exist_ok=True)
    disk = work / "vm.qcow2"
    disk.unlink(missing_ok=True)
    digest = hashlib.sha256(args.driver.read_bytes()).hexdigest()
    digest = {"none": None, "other": "0" * 64, "look": digest + " look",
              "second": digest + " second"}.get(case, digest)
    files = package(work, args.driver, digest, args.trace) + [(kernel, "/System/kernel.bin")]
    overlay(base, disk, files)
    inject_esp_kernel(base / DISK, disk, kernel)
    boot = argparse.Namespace(output=work, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: c + CARD)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"WDDM/{case}"
    wanted, unwanted = CASES[case]
    try:
        with linux_gui.boot(boot, disk) as guest:
            # The driver starts before the login, which has read that far.
            for text in wanted:
                guest.offset = 0
                guest.wait(text, 30)
            guest.screenshot("desktop")
            if case in ("order", "second"):
                compare(guest, work / "second.ppm", 64 if case == "second" else 0)
    finally:
        disk.unlink(missing_ok=True)
        log = (work / "verify.log").read_bytes()
        for line in log.splitlines():
            if b"NT d" in line or b"NT call" in line:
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
    cli.add_argument("--trace", action="store_true", help="name every kernel function that the driver calls")
    cli.add_argument("cases", nargs="*", default=[c for c in ("order", "second", "look", "none", "other") if c in CASES], metavar="CASE", help=", ".join(CASES))
    args = cli.parse_args()
    linux_gui.Guest = Guest
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    for case in args.cases:
        run(case, args, args.base.resolve(strict=True), flat)


if __name__ == "__main__":
    main()
