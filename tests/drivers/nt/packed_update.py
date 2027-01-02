#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""System Update installs a graphics package whose driver is packed as `name.sy_`, in a VM.

    python3 tests/drivers/nt/packed_update.py --kernel KERNEL.elf --updater sysupdate \\
        --driverctl driverctl --output DIR [--before sysupdate]

Needs the network: the VM loads a gigabyte from the Microsoft Update Catalog. The
card is a model with the numbers of the Quadro P520 in a ThinkPad P15s, without a
chip behind its registers, so its driver cannot start work. The test looks at what is
chosen and stored, and that a start was tried. --before is an updater that did not
find the driver yet. It must say so.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from package import REPO, Second
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from pci_card import Card, Server, config_space

AT = "00:09.0"
MIB = 1 << 20


def model(trace):
    bars = {0: (16 * MIB, 0), 1: (256 * MIB, 0xC), 3: (32 * MIB, 0xC)}
    card = Card(config_space(0x10DE, 0x1D34, (0x17AA, 0x22B5), 0xA1, bars, kind=0x030200), bars, trace)
    card.memory[0][:4] = (0x138000A1).to_bytes(4, "little")  # GP108
    return card


def run(args, work):
    base = args.base.resolve(strict=True)
    flat, disk = work / "kernel.bin", args.output / "vm.qcow2"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    disk.unlink(missing_ok=True)
    files = [(flat, "/System/kernel.bin"), (args.updater, "/System/bin/updnew"), (args.driverctl, "/System/bin/driverctl")]
    if args.before:
        files.append((args.before, "/System/bin/updold"))
    overlay(base, disk, files)
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "Treiberkatalog/Quadro P520"
    with (args.output / "registers.log").open("w", buffering=1) as trace:
        server = Server(model(trace), work / "card")

        def qemu(command):
            *shared, device = server.arguments(linux_gui.MEMORY)
            return command + shared + [json.dumps({**json.loads(device), "addr": "9"})]

        boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                                  persistent_overlay=True, adjust_qemu=qemu)
        linux_gui.Guest = Second
        try:
            with linux_gui.boot(boot, disk, fresh=True, online=True, cpus=4) as guest:
                if args.before:
                    out = guest.command(f"updold windows-install {AT}", 900, expected_status=0)
                    linux_gui.check(b"DRIVER NONE" in out, f"the former updater: {out[-600:]!r}")
                    print("PASS the former updater finds no driver in the package", flush=True)
                out = guest.command(f"updnew windows-install {AT}", 1500, expected_status=0)
                print("\n".join(re.findall(r"(?:DRIVER|UPDATE) [^\r\n]*", out.decode(errors="replace"))), flush=True)
                linux_gui.check(b"DRIVER INSTALL " in out, "the updater found no driver")
                print("PASS the driver was found and its signature is valid", flush=True)
                log = (args.output / "verify.log").read_bytes()
                linux_gui.check(b"nvlddmkm" in log, "nobody tried to start the driver")
                print("PASS its start was tried", flush=True)
                if b"DRIVER FAILED" in out:
                    # Nobody is offered it again, and the page still tells why.
                    out = guest.command("updnew windows-list", 300, expected_status=0)
                    linux_gui.check(re.search(rb"DRIVER PAST 00:09\.0 10DE:1D34 030200 \S+ stopped", out),
                                    f"the failed driver is not in the list: {out[-600:]!r}")
                    linux_gui.check(b"DRIVER ITEM 00:09.0" not in out, "the failed driver is offered again")
                    linux_gui.check(b"DRIVER PAST" not in guest.command("updnew windows-list new", 300, expected_status=0),
                                    "the search after login shows it")
                    print("PASS the device stays in the list with the reason", flush=True)
                guest.command("ls /System/Drivers/nt", 20)
                guest.command("ls /System/Drivers/download", 20, expected_status=2)
                print("PASS nothing of the download is left", flush=True)
        finally:
            disk.unlink(missing_ok=True)
    linux_gui.check(not server.failure, f"the model failed: {server.failure}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--updater", type=Path, required=True)
    cli.add_argument("--driverctl", type=Path, required=True)
    cli.add_argument("--before", type=Path)
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
