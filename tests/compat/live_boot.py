#!/usr/bin/env python3
"""Start anyOS from the installer medium without installation (Linux/KVM, OVMF).

memory: from a disc, changes are gone after the next start, full memory is
        reported to programs, other disks stay as they are
stick:  from a USB stick, changes are kept there and the ISO on it stays as it is
file:   a disc boot ignores even a prepared livedata file on another disk
sata:   a raw ISO on an internal disk never acquires a partition
bios, bios-stick: the menu and the desktop without UEFI
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from run import Guest, check  # noqa: E402

SIGNED_IN = rb"(?:authentication complete, uid=|identity switched to uid=|authenticated as \w+\(uid=)1000\b"
FATAL = re.compile(rb"Thread Crash Report|KERNEL PANIC|\[FATAL\]")


class Machine:
    def __init__(self, args, work, name, disks, uefi=True, memory=2048):
        self.log = work / f"{name}.serial"
        monitor = work / f"{name}.sock"
        command = ["qemu-system-x86_64", "-machine", "q35", "-enable-kvm", "-cpu", "host", "-smp", "4",
                   "-m", str(memory), "-display", "none", "-vga", "std", "-net", "none", "-no-reboot",
                   "-serial", f"file:{self.log}", "-monitor", f"unix:{monitor},server=on,wait=off",
                   "-device", "ich9-ahci,id=ahci0", *disks]
        if uefi:
            # A read-only combined firmware can store NvVars on the test
            # disk before the menu opens. Keep variables off the media.
            variables = work / f"{name}-vars.fd"
            shutil.copyfile(args.ovmf_vars, variables)
            command += ["-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={args.ovmf}",
                        "-drive", f"if=pflash,format=raw,unit=1,file={variables}"]
        self.uefi = uefi
        self.work = work
        self.name = name
        self.socket = socket.socket(socket.AF_UNIX)
        with (work / f"{name}.qemu").open("wb") as log:
            self.process = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
        try:
            self.connect(monitor)
        except BaseException:
            self.__exit__()
            raise

    def connect(self, monitor):
        self.socket.settimeout(8)
        for _ in range(150):
            if monitor.exists():
                break
            check(self.process.poll() is None, "QEMU failed during startup")
            time.sleep(.1)
        self.socket.connect(str(monitor))
        self.guest = Guest(self.process, self.socket, self.log, tcg=False)
        # Keys that arrive twice cost more than typing slowly.
        self.guest.delay = .16
        self.guest.start_preview()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.terminate()
        try:
            self.process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.socket.close()

    def shot(self, what):
        path = self.work / f"{self.name}-{what}"
        self.guest.send(f'screendump "{path}.ppm"')
        if not shutil.which("convert"):
            return  # Keep the original PPM.
        subprocess.run(["convert", f"{path}.ppm", f"{path}.png"], check=True)
        Path(f"{path}.ppm").unlink()

    def select(self, entry):
        guest = self.guest
        guest.wait(rb"\[UEFI\] Media menu:" if self.uefi else rb"12345678")
        time.sleep(1)
        self.shot("menu")
        # L starts the entry with the messages that the test waits for.
        for key in ["down"] * entry + ["l"]:
            guest.key(key)

    def start(self, entry, changes, late_device=None):
        """Choose an entry of the menu and wait for the desktop."""
        self.select(entry)
        guest = self.guest
        if late_device:
            guest.wait(rb"Installer found after 0 USB rescans")
            attached = self.log.stat().st_size
            guest.send("device_add " + late_device)
        guest.wait(rb"Live system started, changes: " + changes.encode())
        if late_device:
            # Registration can precede the live mount. Keep the login cursor.
            offset = guest.offset
            guest.offset = attached
            guest.wait(rb"USB Storage: registered as disk ", 45)
            guest.offset = offset
        try:
            guest.wait(SIGNED_IN, 120)
        except TimeoutError:
            self.shot("not-signed-in")
            raise
        time.sleep(6)
        self.shot("desktop")
        guest.open_terminal()

    def finish(self):
        found = FATAL.search(self.log.read_bytes())
        check(not found, f"{found and found[0]} in {self.log}")


def disc(iso):
    return ["-drive", f"id=cd,if=none,media=cdrom,readonly=on,format=raw,file={iso}",
            "-device", "ide-cd,drive=cd,bus=ahci0.0,bootindex=1"]


def usb(image):
    return ["-drive", f"id=stick,if=none,format=qcow2,file={image}", "-device", "qemu-xhci",
            "-device", "usb-storage,drive=stick,bootindex=1"]


def disk(image, kind="raw"):
    # The firmware keeps its own order of the devices on the disk (NvVars), so
    # the place of the disk is given, behind the disc.
    return ["-drive", f"id=hd,if=none,format={kind},file={image}",
            "-device", "ide-hd,drive=hd,bus=ahci0.1,bootindex=2"]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def overlay(base, kind, path, size=None):
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(base.resolve()), "-F", kind, str(path),
                    *([size] if size else [])], check=True)
    return path


# The version of anyOS starts with it.
VERSION = "0."
EXISTING = "/System/etc/inputmon.conf"


def as_root(guest, command, timeout=90, *, expected_status=None):
    """Run a command with sudo. root has no password in the live system."""
    typed = guest.enter

    def enter(text):
        typed(text)
        # Peek only. Guest.command needs the original sudo TID to match
        # the shell exit, not the elevated child launched by sudo.
        start = guest.offset
        guest.wait(rb"spawn: '/System/bin/sudo'")
        guest.offset = start
        time.sleep(1.5)
        guest.key("ret")

    guest.enter = enter
    try:
        return guest.command("sudo " + command, timeout, expected_status=expected_status)
    finally:
        del guest.enter


def change(guest):
    """Overwrite, create and delete, also in the system"""
    check(b"live" in guest.command("whoami"), "not the live user")
    # The system belongs to root here as well.
    guest.command(f"cp /System/version {EXISTING}", expected_status=1)
    guest.command("rm /System/bin/jp2a", expected_status=1)
    guest.command("cp /System/version /Users/live/note")
    as_root(guest, f"cp /System/version {EXISTING}")
    as_root(guest, "mkdir /System/etc/live-test")
    as_root(guest, "cp /System/bin/ls /System/etc/live-test/ls")
    as_root(guest, "rm /System/bin/jp2a")
    kept(guest)


def kept(guest):
    guest.command(f"grep {VERSION} /Users/live/note")
    guest.command(f"grep {VERSION} {EXISTING}")
    guest.command("/System/etc/live-test/ls /System/etc")
    guest.command("ls /System/bin/jp2a", expected_status=2)


def unchanged(image, base):
    """Compare visible sectors, ignoring qcow2 bookkeeping."""
    subprocess.run(["qemu-img", "compare", "-f", "qcow2", "-F", "qcow2",
                    str(image), str(base)], check=True)


def sata(args, work):
    base = overlay(args.iso, "raw", work / "internal-base.qcow2", "8G")
    image = overlay(base, "qcow2", work / "internal.qcow2")
    with Machine(args, work, "internal", disk(image, "qcow2")) as vm:
        vm.start(2, "memory")
        change(vm.guest)
        vm.guest.command("sync")
        vm.finish()
    unchanged(image, base)


def memory(args, work):
    other = work / "other.img"
    with other.open("wb") as f:
        f.truncate(256 << 20)
        f.write(b"\x33" * 4096)
    before = digest(other)
    with Machine(args, work, "memory", disc(args.iso) + disk(other)) as vm:
        vm.start(1, "memory")
        change(vm.guest)
        vm.guest.command("dd if=/dev/zero of=/Users/live/big bs=1M count=4000", 240, expected_status=1)
        vm.guest.command("df")
        vm.guest.command("rm /Users/live/big")
        vm.guest.command("dd if=/dev/zero of=/Users/live/big bs=1M count=100", 120)
        kept(vm.guest)
        vm.finish()
    check(digest(other) == before, "another disk was changed")


def stick(args, work):
    image = overlay(args.iso, "raw", work / "stick.qcow2", "8G")
    with Machine(args, work, "stick-1", usb(image)) as vm:
        vm.start(2, "saved")
        change(vm.guest)
        vm.guest.command("sync")
        vm.finish()
    with Machine(args, work, "stick-2", usb(image)) as vm:
        vm.start(2, "saved")
        kept(vm.guest)
        vm.finish()
    # Except for the partition table, the ISO on the stick is still the same.
    size = args.iso.stat().st_size
    raw = subprocess.run(["qemu-img", "map", "--output=json", str(image)], check=True, capture_output=True, text=True)
    for part in json.loads(raw.stdout):
        if part["depth"] == 0 and part["data"] and part["start"] < size:
            check(part["start"] == 0 and part["length"] <= 65536, f"the ISO was changed at {part['start']}")


def file(args, work):
    image = overlay(args.image, "raw", work / "disk.qcow2")
    with Machine(args, work, "file-1", disk(image, "qcow2")) as vm:
        vm.guest.login(False)
        vm.guest.command("livedata create / 300M", 600)
        vm.guest.command("livedata create / 300M", expected_status=1)
        vm.guest.command("sync")
        vm.finish()
    trial = overlay(image, "qcow2", work / "file-trial.qcow2")
    with Machine(args, work, "file-2", disc(args.iso) + disk(trial, "qcow2")) as vm:
        vm.start(2, "memory")
        change(vm.guest)
        vm.guest.command("sync")
        vm.finish()
    unchanged(trial, image)
    # Without saved data the disk is one like any other: not mounted, but root
    # can do it.
    with Machine(args, work, "file-memory", disc(args.iso) + disk(image, "qcow2")) as vm:
        vm.start(1, "memory")
        as_root(vm.guest, "mkdir /tmp/other")
        as_root(vm.guest, "mount -t fat 2 /tmp/other")
        as_root(vm.guest, "ls /tmp/other/anyos-live.img")
        as_root(vm.guest, "umount /tmp/other")
        vm.finish()
    with Machine(args, work, "file-3", disc(args.iso) + disk(image, "qcow2")) as vm:
        vm.start(2, "memory")
        vm.guest.command("ls /Users/live/note", expected_status=2)
        vm.finish()
    # The installed system still works and has its file.
    with Machine(args, work, "file-4", disk(image, "qcow2")) as vm:
        vm.guest.login(True)
        vm.guest.command("ls /anyos-live.img")
        vm.finish()


def bios(args, work):
    with Machine(args, work, "bios", disc(args.iso), uefi=False) as vm:
        vm.start(1, "memory")
        change(vm.guest)
        vm.finish()


def bios_stick(args, work):
    image = overlay(args.iso, "raw", work / "bios-stick.qcow2", "8G")
    with Machine(args, work, "bios-stick", usb(image), uefi=False) as vm:
        vm.start(2, "saved")
        change(vm.guest)
        vm.finish()


CASES = {"memory": memory, "sata": sata, "stick": stick, "file": file, "bios": bios, "bios-stick": bios_stick}


def firmware_options(parser):
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--ovmf-vars", default="/usr/share/OVMF/OVMF_VARS_4M.fd")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--iso", type=Path, default=Path("build/anyos.iso"))
    parser.add_argument("--image", type=Path, default=Path("build/anyos-uefi.img"), help="an installed anyOS")
    firmware_options(parser)
    parser.add_argument("--case", action="append", choices=CASES)
    args = parser.parse_args()
    folder = Path(tempfile.mkdtemp(prefix="live-", dir="build")).resolve()
    print(folder)
    for case in args.case or CASES:
        CASES[case](args, folder)
        print(f"{case} PASS", flush=True)
