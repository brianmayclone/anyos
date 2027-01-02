#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""System Update offers the driver of the maker for the only graphics card, and nothing
but a click installs it. In a VM.

    python3 tests/drivers/nt/only_card.py --maker nvidia|amd --kernel KERNEL.elf --programs DIR --output DIR

Needs the network: the VM loads a package of up to a gigabyte from the Microsoft Update
Catalog. DIR has sysupdate, driverctl, settings, devicemanager, compositor and libanyui.so. The
compositor has to be a current one: it tells whether somebody is there. The card is a
model with the numbers of a real one and no chip behind its registers, so its driver cannot
start work. anyOS cannot know whether the screen is dark then, so the computer has to
restart with its standard display and must not try the driver again.
"""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from package import REPO
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from pci_card import Card, Server, config_space

AT = "00:09.0"
RESTARTS = b"the computer restarts with the standard display"
MIB = 1 << 20
# Vendor, device, revision (AMD's packages name it), a word at the start of the registers, memory ranges, the driver
CARDS = {
    "nvidia": (0x10DE, 0x1F08, 0xA1, 0x166000A1, {0: (16 * MIB, 0), 1: (256 * MIB, 0xC), 3: (32 * MIB, 0xC)}, b"nvlddmkm"),
    "amd": (0x1002, 0x687F, 0xC1, 0, {0: (256 * MIB, 0xC), 2: (2 * MIB, 0xC), 5: (MIB // 2, 0)}, b"amdkmdag"),
}
PLACES = {"sysupdate": "/System/bin/sysupdate", "driverctl": "/System/bin/driverctl",
          "settings": "/Applications/Settings.app/Settings", "compositor": "/System/compositor/compositor",
          "libanyui.so": "/Libraries/libanyui.so",
          "devicemanager": "/Applications/Device Manager.app/Device Manager"}


def run(args, work):
    vendor, device, revision, first, bars, driver = CARDS[args.maker]
    base = args.base.resolve(strict=True)
    flat, disk, log = work / "kernel.bin", args.output / "vm.qcow2", args.output / "verify.log"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    disk.unlink(missing_ok=True)
    overlay(base, disk, [(flat, "/System/kernel.bin"), *((args.programs / n, p) for n, p in PLACES.items()),
                         (REPO / "sysroot/System/translations/de.json", "/System/translations/de.json")])
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"Treiberkatalog/{args.maker} allein"
    with (args.output / "registers.log").open("w", buffering=1) as trace:
        card = Card(config_space(vendor, device, (0x1AF4, 0x1100), revision, bars, kind=0x030000), bars, trace)
        card.memory[0][:4] = first.to_bytes(4, "little")
        server = Server(card, work / "card")

        def qemu(command):
            command[command.index("-vga") + 1] = "none"
            *shared, model = server.arguments(linux_gui.MEMORY)
            return command + ["-device", "ramfb"] + shared + [json.dumps({**json.loads(model), "addr": "9"})]

        boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                                  persistent_overlay=True, adjust_qemu=qemu)
        try:
            with linux_gui.boot(boot, disk, fresh=True, online=True, cpus=4) as guest:
                item = f"DRIVER ITEM {AT} choice {vendor:04X}:{device:04X} 030000 - ".encode()
                out = guest.command("sysupdate windows-list", 120, expected_status=0)
                linux_gui.check(item in out, f"no offer: {out[-500:]!r}")
                print("PASS the driver is offered as a choice", flush=True)
                out = guest.command("sysupdate windows-list new", 120, expected_status=0)
                linux_gui.check(b"DRIVER ITEM" not in out, "the search after login takes it")
                out = guest.command(f"sysupdate install-all {AT}", 120, expected_status=0)
                linux_gui.check(b"UPDATE ERROR device" in out, f"installed with all others: {out[-500:]!r}")
                linux_gui.check(driver not in log.read_bytes(), "the driver is there without a click")
                print("PASS nothing installs it by itself", flush=True)
                for name, program in (("update", '"/Applications/Settings.app/Settings" --update'),
                                      ("devices", '"/Applications/Device Manager.app/Device Manager"')):
                    guest.enter(f"{program} &")
                    time.sleep(20)
                    guest.screenshot(name)
                    guest.key("alt-f4")
                    time.sleep(1)
                before = len(log.read_bytes())
                guest.enter(f"sysupdate windows-install {AT}")
                end = re.compile(rb"DRIVER (FAILED|DONE|STORED|RESTART|NONE)\b|UPDATE ERROR")
                for _ in range(1500):
                    if guest.process.poll() is not None or end.search(log.read_bytes()[before:]):
                        break
                    time.sleep(1)
                # -no-reboot: QEMU ends when the computer restarts. Programs have 8 seconds to close.
                try:
                    guest.process.wait(60)
                except subprocess.TimeoutExpired:
                    guest.screenshot("no-restart")
                text = log.read_bytes()[before:]
                print("\n".join(re.findall(r"(?:DRIVER|UPDATE|NT display:|graphics:) ?[^\r\n]*", text.decode(errors="replace"))[-30:]), flush=True)
                linux_gui.check(b"DRIVER INSTALL " in text and driver in text, "nobody tried to start the driver")
                linux_gui.check(b"DRIVER FAILED" in text, "the driver of a card without a chip has not failed")
                linux_gui.check(guest.process.poll() is not None and RESTARTS in text, "the screen stays as the driver left it")
                print("PASS a click tries it, and after the failure the computer restarts", flush=True)
            # A model serves one start.
            card = Card(config_space(vendor, device, (0x1AF4, 0x1100), revision, bars, kind=0x030000), bars, trace)
            card.memory[0][:4] = first.to_bytes(4, "little")
            server = Server(card, work / "again")
            with linux_gui.boot(boot, disk, online=True, cpus=4) as guest:
                guest.command("ls /System/bin/driverctl", 60, expected_status=0)
                time.sleep(8)
                guest.screenshot("restarted")
                linux_gui.check(driver + b": loaded" not in log.read_bytes(), "the driver started again")
                print("PASS the standard display is back, and the driver stays off", flush=True)
        finally:
            disk.unlink(missing_ok=True)
    linux_gui.check(not server.failure, f"the model failed: {server.failure}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--maker", choices=CARDS, required=True)
    cli.add_argument("--programs", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
