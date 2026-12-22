#!/usr/bin/env python3
"""Show buffers of a graphics card on the anyOS desktop (Linux/KVM, OVMF).

Boots a full desktop with the Intel driver and the register model, and runs
Linux programs in LXE. --sysroot is a staged system with an installed LXE.
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
import linux_gui

COLORS = [bytes.fromhex(c) for c in ("12c48b", "3461d9", "e8a11c")]


def stage(args):
    """Add ours to the staged system and make a disk of it."""
    root, build = args.sysroot, ROOT / "build"
    rootfs = root / "System/var/lxe/rootfs"
    modules = root / "System/Drivers/modules"
    modules.mkdir(parents=True, exist_ok=True)
    shutil.copy(args.module, modules / args.module.name)
    (root / "System/etc/modules.conf").write_text("" if args.without_card else args.module.stem + "\n")
    shutil.copy(build / "sysroot/System/bin/lxegui", root / "System/bin/lxegui")
    if args.libraries:
        shutil.copytree(args.libraries, rootfs, symlinks=True, dirs_exist_ok=True)
    (rootfs / "opt").mkdir(exist_ok=True)
    shutil.copy(args.client, rootfs / "opt/cardwin")
    disk = args.output / "disk.img"
    with (args.output / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
                        "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "4096", "--sysroot", root, "--reset"],
                       stdout=log, stderr=subprocess.STDOUT, check=True)
    return disk


def run(guest, commands):
    for i, command in enumerate(commands):
        time.sleep(1)  # the last window may still have the keyboard
        guest.enter(command)
        try:
            log = guest.wait(guest.done, 8)
        except TimeoutError: # shows a window until it is told to stop
            guest.screenshot(f"run{i}")
            guest.key("esc")  # its window has the keyboard
            log = guest.wait(guest.done, 10)
            time.sleep(1)
        print(f"== {command}\n" + log.decode(errors="replace"))


def main():
    cli = linux_gui.parser()
    cli.add_argument("--sysroot", type=Path, required=True, help="will be changed")
    cli.add_argument("--module", type=Path, default=ROOT / "build/amdgpu/i915.mod")
    cli.add_argument("--client", type=Path, required=True, help="card_window.c, built for the guest")
    cli.add_argument("--libraries", type=Path, help="Linux files to add, such as Mesa's drivers")
    cli.add_argument("--without-card", action="store_true", help="check that programs get the usual display")
    cli.add_argument("--run", action="append", default=[], help="another command after the test")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = stage(args)
    socket = args.output / "card.sock"
    socket.unlink(missing_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/Fenster ohne Karte" if args.without_card else
                          "GPU/Fenster mit Intel nachgebildet")
    if args.without_card:
        with linux_gui.boot(args, disk, fresh=True) as guest:
            guest.enter("lxe gui /opt/cardwin")
            log = guest.wait(rb"CARD FAIL[^\n]*", 40)
            linux_gui.check(b"CARD display 127.0.0.1:" in log and b": DRI3" in log, "not the usual display")
            guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=1 ", 10)
            time.sleep(1)
            print("PASS usual display without a card")
            run(guest, args.run)
        return
    with (args.output / "model.log").open("w") as log:
        model = subprocess.Popen([sys.executable, ROOT / "tests/drivers/intel_gpu.py", "--socket", socket,
                                  "--trace", args.output / "model.trace"], stdout=log, stderr=log)

    def adjust(command):
        # Intel's graphics is always at 2.0, and QEMU places it last.
        command = [c + ",addr=4" if c == "ahci,id=ahci0" else
                   c + ",addr=5" if c == "virtio-net-pci,netdev=n0" else c for c in command]
        return command + [
            "-machine", "q35,memory-backend=ram", "-object", "memory-backend-memfd,id=ram,size=6144M,share=on",
            "-device", '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"%s"}}' % socket]

    args.adjust_qemu = adjust
    try:
        while not socket.exists():
            linux_gui.check(model.poll() is None, "the register model did not start")
            time.sleep(.05)
        with linux_gui.boot(args, disk, fresh=True) as guest:
            guest.enter("lxe gui /opt/cardwin")
            log = guest.wait(rb"CARD (SHOWN|FAIL[^\n]*)", 40)
            print(b"\n".join(l for l in log.splitlines() if b"CARD" in l).decode(errors="replace"))
            linux_gui.check(b"CARD SHOWN" in log, "the client failed")
            time.sleep(.5)
            path = args.output / "window.ppm"
            guest.send(f'screendump "{path}"')
            frame = path.read_bytes()
            guest.screenshot("window")
            linux_gui.check(frame.count(COLORS[2]) >= 640 * 400 * 97 // 100, "the last frame is not on the desktop")
            linux_gui.check(b"\xff\x00\xff" * 8 not in frame, "bytes between the rows are visible")
            log = guest.wait(rb"CARD (PASS|FAIL[^\n]*)", 20)
            linux_gui.check(b"CARD PASS" in log, "the client failed at the end")
            guest.wait(guest.done, 20)
            print("PASS window on the desktop")
            run(guest, args.run)
    finally:
        model.terminate()
        model.wait()


if __name__ == "__main__":
    main()
