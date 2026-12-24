#!/usr/bin/env python3
"""A graphics driver that gives up tells so at the first login, without a search for one (Linux/KVM, OVMF).

    python3 tests/drivers/graphics_stopped.py --card intel|amd|nvidia --module FILE --sysroot DIR \\
        --bootloader FILE --output DIR

The card is there, but all its registers read as ones. The third last entry of
--bootloader has to ask for its driver. Look at first.png and desktop.png.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
import linux_gui

CARDS = {"intel": ("i915.mod", ["intel_gpu.py", "--fault", "gone"]),
         "amd": ("amdgpu.mod", ["dead_card.py", "--card", "1002:73bf"]),
         "nvidia": ("nvidia.mod", ["dead_card.py", "--card", "10de:2b85"])}


def main():
    cli = linux_gui.parser()
    cli.add_argument("--card", choices=CARDS, required=True)
    cli.add_argument("--module", type=Path, help="without it the driver is missing altogether")
    cli.add_argument("--sysroot", type=Path, required=True)
    cli.add_argument("--bootloader", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    name, model = CARDS[args.card]
    place, build, disk = args.sysroot / "System/Drivers/modules" / name, ROOT / "build", args.output / "disk.img"
    place.parent.mkdir(parents=True, exist_ok=True)
    if args.module:
        shutil.copy(args.module, place)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", args.bootloader,
                    "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", disk, "--image-size", "4096", "--sysroot", args.sysroot, "--reset"],
                   stdout=subprocess.DEVNULL, check=True)
    place.unlink(missing_ok=True)
    socket = args.output / "card.sock"
    socket.unlink(missing_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", f"GPU/{args.card} driver gives up")
    with (args.output / "model.log").open("w") as log:
        card = subprocess.Popen([sys.executable, ROOT / "tests/drivers" / model[0], "--socket", socket, *model[1:]],
                                stdout=log, stderr=log)

    def adjust(command):
        command = [c + ",addr=4" if c == "ahci,id=ahci0" else
                   c + ",addr=5" if c == "virtio-net-pci,netdev=n0" else c for c in command]
        return command + [
            "-machine", "q35,memory-backend=ram", "-object", "memory-backend-memfd,id=ram,size=6144M,share=on",
            "-global", "q35-pcihost.pci-hole64-size=0", "-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=0",
            "-device", '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"%s"}}' % socket]

    args.adjust_qemu = adjust
    first = []

    class Guest(linux_gui.Guest):
        def open_terminal(self):
            """First the message, which the desktop waits for"""
            self.wait(rb"first_present tid=\d+ win=\d+ size=560x", 20)
            time.sleep(2)
            self.screenshot("first")
            first.append(1)
            self.send("mouse_move 0 0")
            for key in ("tab", "ret"):
                self.key(key)
            super().open_terminal()

    linux_gui.Guest = Guest
    try:
        while not socket.exists():
            linux_gui.check(card.poll() is None, "the model did not start")
            time.sleep(.05)
        keys = ("esc", *["down"] * 20, "up", "up", "ret")
        with linux_gui.boot(args, disk, fresh=True, boot_keys=keys) as guest:
            guest.screenshot("desktop")
    finally:
        try:
            card.wait(5)
        except subprocess.TimeoutExpired:
            card.kill()
        disk.unlink(missing_ok=True)
    text = (args.output / "verify.log").read_text(errors="replace")
    good = bool(first) and "no picture for the desktop" in text
    print("message and desktop:", "PASS" if good else "FAIL")
    return not good


if __name__ == "__main__":
    sys.exit(main())
