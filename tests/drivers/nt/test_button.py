#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Device Manager offers the test of a stored graphics driver for the card of a
virtual machine only, in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/test_button.py --package viogpudo/w11/amd64 --output DIR

The package comes unchanged from virtio-win. A second card carries the number of
a real maker (QEMU's ati-vga). For that one only the note of a stored package is
made up, since no driver exists for it. The pictures show both cards, and the
real one again with a planned test, which can be called off.
"""
import argparse
import os
from pathlib import Path
import sys
import tempfile
import time

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "tests/compat"))
import linux_gui
from common_base import overlay
from package import AT, REQUEST, STORE, Guest
from setup_handover import programs

REAL = "1002:5046"
VIRTUAL = "1af4:1050"
APP = "/Applications/Device Manager.app/"


class Third(Guest):
    """Two cards have no driver, so the question of Settings is higher than for one."""
    def open_terminal(self):
        self.wait(rb"first_present tid=[\s\S]{0,256}?\bsize=560x\d+\b", 60)
        self.key("esc")
        super().open_terminal()


def run(args, work):
    base = args.base.resolve(strict=True)
    built = programs(work, base / "buildsystem/anyelf", ("devicemanager", "driverctl"))
    note = work / "install.conf"
    note.write_text("class=display\n")
    order = work / "order"
    order.write_text(f"00:09.0 {REAL} 0000:0000 00 {'0' * 64}\n")
    package = [p for p in args.package.iterdir() if p.is_file() and p.suffix != ".pdb"]
    inf = next(p.name for p in package if p.suffix == ".inf")
    files = [(built["driverctl"], "/System/bin/driverctl"), (built["devicemanager"], APP + "Device Manager"),
             (REPO / "apps/devicemanager/Info.conf", APP + "Info.conf"),
             (note, f"{STORE.rsplit('/', 1)[0]}/{REAL.replace(':', '-')}/install.conf"), (order, "/System/gfx/order")]
    files += [(p, f"/System/gfx/good/{p.name}") for p in package]
    if args.anyui:
        files.append((args.anyui, "/Libraries/libanyui.so"))
    disk = work / "vm.qcow2"
    overlay(base, disk, files)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Testknopf"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              adjust_qemu=lambda c: c + ["-device", "virtio-gpu-pci,id=second,addr=8",
                                                         "-device", "ati-vga,id=third,addr=9"])
    linux_gui.Guest = Third
    with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
        guest.command(f"driverctl package-install {AT} /System/gfx/good/{inf}", 60, expected_status=0)
        guest.command(f"ls {STORE.rsplit('/', 1)[0]}/{REAL.replace(':', '-')}/install.conf", 20, expected_status=0)

        def show(card, name):
            guest.enter(f'"{APP}Device Manager" &')
            guest.wait(rb"first_present tid=", 60)
            time.sleep(4)
            guest.key("tab")
            guest.text(card)
            guest.screenshot(name)
            guest.key("alt-f4")
            guest.screenshot(name + "-closed")

        show(VIRTUAL, "virtual")
        show(REAL, "real")
        guest.command(f"cp /System/gfx/order {REQUEST}", 20, expected_status=0)
        show(REAL, "real-planned")
    print("Look at the pictures in", args.output)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
