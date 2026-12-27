#!/usr/bin/env python3
"""A graphics driver that gives up tells so at the first login, without a search for one (Linux/KVM, OVMF).

    python3 tests/drivers/graphics_stopped.py --card intel|amd|nvidia --module FILE --sysroot DIR \\
        --bootloader FILE --output DIR

The card is there, but all its registers read as ones. The start
entry "Intel 3D driver test" of --bootloader (for AMD "AMD 3D driver test") has to
ask for its driver ("verbose gpu=i915", "gpu=amdgpu" or "gpu=nvidia-open").
Look at first.png and desktop.png.

--later: the first start does not ask for the driver, the next two do. Only the
second one shows a notification, see second.png.
"""
import contextlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
import linux_gui
from intel_boot import entry_keys

CARDS = {"intel": ("i915.mod", ["intel_gpu.py", "--fault", "gone"]),
         "amd": ("amdgpu.mod", ["dead_card.py", "--card", "1002:73bf"]),
         "nvidia": ("nvidia.mod", ["dead_card.py", "--card", "10de:2b85"])}


def later(args, disk, card, keys):
    overlay, seen = args.output / "disk.qcow2", []
    overlay.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, overlay], check=True)
    args.persistent_overlay = True

    class Guest(linux_gui.Guest):
        def open_terminal(self):
            if not seen:
                # The first sign-in looks for a driver and finds no server.
                self.wait(rb"first_present tid=\d+ win=\d+ size=560x", 20)
                time.sleep(12)
            time.sleep(3)
            self.screenshot(("first", "second", "third")[len(seen)])
            if not seen:
                self.send("mouse_move 0 0")
                for key in ("tab", "ret"):
                    self.key(key)
            time.sleep(4)
            super().open_terminal()
            history = "/tmp/.notification_history.json"
            self.command(f"touch {history}", 30)
            shown = self.command(f"cat {history}", 30).count(b"Graphics acceleration did not")
            self.command(f"rm {history}", 30)
            self.command("sync", 30)
            text = self.log.read_text(errors="replace")
            seen.append((shown, "size=560x" in text, "no picture for the desktop" in text))

    linux_gui.Guest = Guest
    try:
        for start in range(3):
            with card(), linux_gui.boot(args, overlay, fresh=not start, boot_keys=keys() if start else ("v",)):
                pass
    finally:
        disk.unlink(missing_ok=True)
        overlay.unlink(missing_ok=True)
    print("notifications, setup window, driver gave up:", seen)
    good = [s[0] for s in seen] == [0, 1, 0] and not seen[1][1] and not seen[2][1] and seen[1][2] and seen[2][2]
    print("one notification:", "PASS" if good else "FAIL")
    return not good


def main():
    cli = linux_gui.parser()
    cli.add_argument("--card", choices=CARDS, required=True)
    cli.add_argument("--module", type=Path, help="without it the driver is missing altogether")
    cli.add_argument("--sysroot", type=Path, required=True)
    cli.add_argument("--bootloader", type=Path, required=True)
    cli.add_argument("--later", action="store_true", help="the driver gives up after the first sign-in")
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
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", f"GPU/{args.card} driver gives up")

    @contextlib.contextmanager
    def card():
        socket.unlink(missing_ok=True)
        with (args.output / "model.log").open("w") as log:
            process = subprocess.Popen([sys.executable, ROOT / "tests/drivers" / model[0], "--socket", socket,
                                        *model[1:]], stdout=log, stderr=log)
        try:
            while not socket.exists():
                linux_gui.check(process.poll() is None, "the model did not start")
                time.sleep(.05)
            yield
        finally:
            try:
                process.wait(5)
            except subprocess.TimeoutExpired:
                process.kill()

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

    keys = lambda: entry_keys(  # NVIDIA in place of Intel
        args.output / "verify.log", f"anyOS ({'AMD' if args.card == 'amd' else 'Intel'} 3D driver test)")
    if args.later:
        return later(args, disk, card, keys)
    linux_gui.Guest = Guest
    try:
        with card(), linux_gui.boot(args, disk, fresh=True, boot_keys=keys()) as guest:
            guest.screenshot("desktop")
    finally:
        disk.unlink(missing_ok=True)
    text = (args.output / "verify.log").read_text(errors="replace")
    good = bool(first) and "no picture for the desktop" in text
    print("message and desktop:", "PASS" if good else "FAIL")
    return not good


if __name__ == "__main__":
    sys.exit(main())
