#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""How far a maker's unmodified Wi-Fi driver gets with a modelled card in a VM.

    python3 tests/drivers/nt/wifi_card.py --card mt7921 --package DIR --image mtkwl6ex.sys \\
        --base DIR --kernel KERNEL.elf --output DIR [--seconds 60] [--trace 1]

The card has the numbers and registers of the real one as far as its model goes,
see tests/drivers/pci_card.py. It has no radio. This computer's own cards are
not used. The result is a list of steps and a log of the registers.
"""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parents[1] / "compat"), str(HERE.parent), str(HERE.parent / "mediatek")]
from card import MediaTek  # noqa: E402
from common_base import DISK, overlay  # noqa: E402
from overlay_files import inject_esp_kernel  # noqa: E402
from pci_card import Card, Server, config_space  # noqa: E402

MEMORY = 3072


class Intel9260(Card):
    """Only what comes before the firmware: clock, owner and identity."""

    def __init__(self, trace=None):
        bars = {0: (1 << 14, 0x4)}
        super().__init__(config_space(0x8086, 0x2526, (0x8086, 0x0014), 0x29, bars), bars, trace)
        self.reset()

    def reset(self):
        super().reset()
        self.put(0x028, 0x321)
        self.put(0x09c, 0x105100)

    def written(self, bar, at, size, old):
        if at == 0x024:
            value = self.reg(at)
            self.put(at, value | 1 if value & 0xc else value & ~1)
        elif at == 0x020 and self.reg(at) & 0x200:
            self.put(at, self.reg(at) | 0x100)
        elif at in (0x008, 0x010):
            self.put(at, old & ~self.reg(at))


CARDS = {"mt7921": (lambda t: MediaTek(0x7961, t), "14C3:7961"),
         "mt7922": (lambda t: MediaTek(0x7922, t), "14C3:7922"),
         "ac9260": (Intel9260, "8086:2526")}
NOTED = re.compile(rb"NT driver|NT |PANIC|panicked|EXCEPTION|driver stays|\[wlan|wifi", re.I)


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--card", choices=CARDS, required=True)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--image", required=True)
    cli.add_argument("--base", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--seconds", type=int, default=60)
    cli.add_argument("--trace", type=int, default=1)
    args = cli.parse_args()
    work = args.output.resolve()
    work.mkdir(parents=True, exist_ok=True)
    make, ids = CARDS[args.card]
    (work / "driver.conf").write_text(
        f"service={args.card}\nimage={args.image}\nclass=ndis\nreplace=yes\ntrace={args.trace}\nmatch={ids}\n")
    folder = f"/System/Drivers/nt/{args.card}/"
    wanted = [args.package / args.image, *sorted(args.package.glob("*.bin"))]
    flat, disk, log = work / "kernel.bin", work / "vm.qcow2", work / "guest.log"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    disk.unlink(missing_ok=True)
    base = args.base.resolve(strict=True)
    overlay(base, disk, [(work / "driver.conf", folder + "driver.conf"), (flat, "/System/kernel.bin"),
                         *((f, folder + f.name) for f in wanted)])
    inject_esp_kernel(base / DISK, disk, flat)
    short = Path(tempfile.mkdtemp())
    try:
        with (work / "registers.log").open("w", buffering=1) as trace:
            card = make(trace)
            server = Server(card, short / "card")
            guest = subprocess.Popen([
                "qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", str(MEMORY),
                *server.arguments(MEMORY), "-display", "none", "-vga", "std", "-no-reboot", "-nic", "none",
                "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                "-drive", f"if=none,id=os,format=qcow2,cache=unsafe,file={disk}",
                "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0", "-serial", f"file:{log}"],
                stdout=(work / "qemu.log").open("w"), stderr=subprocess.STDOUT)
            end = time.monotonic() + args.seconds
            while time.monotonic() < end and guest.poll() is None:
                time.sleep(1)
            ran = guest.poll() is None
            guest.terminate()
            guest.wait(20)
    finally:
        disk.unlink(missing_ok=True)
        flat.unlink(missing_ok=True)
        shutil.rmtree(short, ignore_errors=True)
    if not ran:
        print("QEMU ended early:", *(work / "qemu.log").read_text(errors="replace").splitlines()[:8], sep="\n  ")
    for line in log.read_bytes().splitlines():
        if NOTED.search(line):
            print("  ", line.decode(errors="replace")[:220])
    print(f"guest ran to the end: {ran}, interrupts of the card: {card.interrupts}, model error: {server.failure}")
    if hasattr(card, "loaded"):
        print(f"firmware loaded: {card.loaded} bytes, started: {card.started}, commands: {len(card.commands)}")


if __name__ == "__main__":
    main()
