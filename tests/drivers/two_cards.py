#!/usr/bin/env python3
"""Desktop on the picture of the firmware in a notebook with two graphics chips (Linux/KVM, OVMF).

    python3 tests/drivers/two_cards.py --sysroot DIR --bootloader FILE --output DIR

Models of an Intel HD Graphics 530 and an NVIDIA Quadro M2200, as in a Dell
Precision 7520. The picture lies in plain memory (ramfb), so the firmware names
neither chip as its owner, and nothing answers at the ports of QEMU's own card.
The desktop has to show there all the same, with one size and without a touch
of either chip. With --rest the picture is on QEMU's own card and the start menu
entry "Second graphics chip asleep" is taken, for which --bootloader has to ask
with "verbose gpu=rest" instead of "bootlog gpu=rest": only the NVIDIA chip has to sleep. Look at
verify-desktop.png.
"""
import contextlib
import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
import linux_gui
from desktop_copy import size_program
from intel_boot import entry_keys

CARDS = {"intel": ["dead_card.py", "--card", "8086:191b"],
         "nvidia": ["dead_card.py", "--card", "10de:1436"]}


def colours(picture):
    from PIL import Image
    with Image.open(picture) as image:
        return len(image.convert("RGB").resize((256, 192)).getcolors(256 * 192))


def main():
    cli = linux_gui.parser()
    cli.add_argument("--sysroot", type=Path, required=True)
    cli.add_argument("--bootloader", type=Path, required=True)
    cli.add_argument("--rest", action="store_true", help="take the start menu entry that lets the second chip sleep")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    size_program(args.output, args.sysroot / "System/bin/screensize")
    build, disk = ROOT / "build", args.output / "disk.img"
    (args.output / "verify-desktop.png").unlink(missing_ok=True)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", args.bootloader,
                    "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", disk, "--image-size", "4096", "--sysroot", args.sysroot, "--reset"],
                   stdout=subprocess.DEVNULL, check=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/two graphics chips")

    @contextlib.contextmanager
    def cards():
        running = []
        for name, model in CARDS.items():
            socket = args.output / f"{name}.sock"
            socket.unlink(missing_ok=True)
            with (args.output / f"{name}.log").open("w") as log:
                running.append(subprocess.Popen([sys.executable, "-u", ROOT / "tests/drivers" / model[0], "--socket", socket,
                                                 *model[1:]], stdout=log, stderr=log))
            while not socket.exists():
                linux_gui.check(running[-1].poll() is None, "the model did not start")
                time.sleep(.05)
        try:
            yield
        finally:
            for process in running:
                try:
                    process.wait(5)
                except subprocess.TimeoutExpired:
                    process.kill()

    def adjust(command):
        command = [c + ",addr=4" if c == "ahci,id=ahci0" else
                   c + ",addr=5" if c == "virtio-net-pci,netdev=n0" else c for c in command]
        if not args.rest:
            command[command.index("-vga") + 1] = "none"
            command += ["-device", "ramfb"]
        card = '{"driver":"vfio-user-pci","bus":"%s","addr":"%s","socket":{"type":"unix","path":"%s"}}'
        return command + [
            "-machine", "q35,memory-backend=ram", "-object", "memory-backend-memfd,id=ram,size=6144M,share=on",
            "-global", "q35-pcihost.pci-hole64-size=0", "-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=0",
            "-device", "pcie-root-port,id=peg,addr=7.0,chassis=1",
            "-device", card % ("pcie.0", "2.0", args.output / "intel.sock"),
            "-device", card % ("peg", "0.0", args.output / "nvidia.sock")]

    class Guest(linux_gui.Guest):
        def open_terminal(self):
            """The first sign-in looks for a driver and finds no server."""
            self.wait(rb"first_present tid=\d+ win=\d+ size=560x", 20)
            time.sleep(12)
            self.screenshot("first")
            self.send("mouse_move 0 0")
            for key in ("tab", "ret"):
                self.key(key)
            time.sleep(4)
            super().open_terminal()

    linux_gui.Guest = Guest
    keys = ("v",)
    if args.rest:
        keys = entry_keys(args.output / "verify.log", "anyOS (Second graphics chip asleep)")
    args.adjust_qemu = adjust
    good = True
    try:
        with cards(), linux_gui.boot(args, disk, fresh=True, boot_keys=keys) as guest:
            if not args.rest:
                guest.enter("screensize")
                guest.wait(rb"SIZE end", 20)
                guest.enter("screensize 1280 1024")  # refused, or the picture would be gone
                guest.wait(rb"SIZE 1280x1024 answer", 30)
                time.sleep(4)
            guest.screenshot("desktop")
    except (RuntimeError, OSError, AssertionError) as why:
        print("desktop:", why)
        good = False
    finally:
        disk.unlink(missing_ok=True)
    text = (args.output / "verify.log").read_text(errors="replace")
    print("\n".join(re.findall(r".*(?:GPU driver:|\[DP\] graphics|firmware scanout|GPU rest).*", text)))
    sizes = re.findall(r"SIZE offered (\S+)", text)
    now = re.findall(r"SIZE 1280x1024 answer .*", text)
    print("sizes offered:", *sizes, "|", *now)
    good &= args.rest or sizes == ["1024x768"] and "now Some((1024, 768))" in "".join(now)
    for name in CARDS:
        told = (args.output / f"{name}.log").read_text().splitlines()[-1]
        print(f"{name}: {told}")
        state = 3 if args.rest and name == "nvidia" else 0
        good &= told == f"registers: 0 reads, 0 writes, sleep state D{state}"
    pictures = args.output / "verify-desktop.png"
    shown = colours(pictures) if pictures.exists() else 0
    print("colours on the screen:", shown)
    good &= shown > 200 and (args.rest or "GPU driver: Firmware framebuffer" in text)
    print("desktop beside two chips:", "PASS" if good else "FAIL")
    return not good


if __name__ == "__main__":
    sys.exit(main())
