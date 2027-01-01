#!/usr/bin/env python3
"""Exercise the NTFS resize backend on disposable disks booted into Setup.

Requires Linux/KVM, OVMF, ntfs-3g utilities and util-linux. Retains logs and
screenshots in the output directory; no host block devices are opened.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import tempfile
import time

SECTOR = 512
MIB = 1024 * 1024
START = 2048
ORIGINAL = 96 * 2048
SHRUNK = 48 * 2048
SECOND_START = 104 * 2048
SECOND_SIZE = 32 * 2048
DATA_GUID = "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"


def command(log, *args, data=None, ok=True):
    with log.open("wb") as f:
        result = subprocess.run(args, input=data, stdout=f, stderr=subprocess.STDOUT)
    if (result.returncode == 0) != ok:
        raise AssertionError(f"{args[0]} exited {result.returncode}: {log.read_text(errors='replace')}")
    return log.read_bytes()


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def partition_image(disk, dest, start, length):
    with disk.open("rb") as src, dest.open("wb") as out:
        src.seek(start * SECTOR)
        remaining = length * SECTOR
        while remaining:
            chunk = src.read(min(MIB, remaining))
            assert chunk
            out.write(chunk)
            remaining -= len(chunk)


def insert(disk, volume, start):
    with disk.open("r+b") as dst, volume.open("rb") as src:
        dst.seek(start * SECTOR)
        shutil.copyfileobj(src, dst)


def fixture(folder, output):
    disk = folder / "target.img"
    with disk.open("wb") as f:
        f.truncate(160 * MIB)
    table = (f"label: gpt\nstart={START}, size={ORIGINAL}, type={DATA_GUID}, name=Windows\n"
             f"start={SECOND_START}, size={SECOND_SIZE}, type={DATA_GUID}, name=Other\n")
    command(output / "partition.log", "sfdisk", "--no-reread", "--no-tell-kernel",
            disk, data=table.encode())
    clean = folder / "clean.img"
    dirty = folder / "dirty.img"
    payload = folder / "payload.bin"
    with payload.open("wb") as f:
        # Deterministic, non-sparse content large enough to exceed the tiny
        # minimum-size request below and exercise NTFS non-resident data.
        block = b"".join(hashlib.sha256(struct.pack("<I", i)).digest() for i in range(32768))
        for _ in range(8):
            f.write(block)
    for volume, size, start in ((clean, ORIGINAL, START), (dirty, SECOND_SIZE, SECOND_START)):
        with volume.open("wb") as f:
            f.truncate(size * SECTOR)
        command(output / f"{volume.stem}-mkntfs.log", "mkntfs", "-F", "-Q", volume)
        command(output / f"{volume.stem}-ntfscp.log", "ntfscp", volume, payload, "/payload.bin")
        if volume == dirty:
            # ntfsfix without --clear-dirty schedules a Windows check.
            command(output / "dirty-ntfsfix.log", "ntfsfix", volume)
            rejected = command(output / "dirty-host-check.log", "ntfsresize", "--info", volume, ok=False)
            assert b"scheduled for check" in rejected
        else:
            command(output / "clean-host-check.log", "ntfsresize", "--info", volume)
        insert(disk, volume, start)
    return disk, payload, digest(dirty)


class Setup:
    def __init__(self, args, folder, disk):
        self.args = args
        self.folder = folder
        self.disk = disk
        self.serial = args.output / "serial.log"
        self.offset = 0

    def wait(self, pattern, timeout=120):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            if self.vm.poll() is not None:
                raise RuntimeError(f"Guest terminated: {self.serial}")
            self.wake()
            data = self.serial.read_bytes()
            if b"KERNEL PANIC" in data or b"Thread Crash Report" in data:
                raise AssertionError(f"Guest crashed: {self.serial}")
            match = re.search(pattern, data[self.offset:])
            if match:
                self.offset += match.end()
                return match
            time.sleep(.1)
        raise TimeoutError(f"{pattern!r}: {self.serial}")

    def wake(self):
        """See wake() in tests/compat/installer_boot.py."""
        if hasattr(self, "monitor"):
            self.monitor.sendall(b"info name\n")
            try:
                self.monitor.recv(65536)
            except TimeoutError:
                pass

    def key(self, key):
        self.monitor.sendall(f"sendkey {key} 50\n".encode())
        # Not faster than QEMU presses and releases them, see tests/compat/run.py.
        time.sleep(.12 * (key.count("-") + 1))
        try:
            self.monitor.recv(65536)
        except TimeoutError:
            pass

    def enter(self, text):
        # The Setup console uses a German QWERTZ keyboard by default.
        mapping = {" ": "spc", "-": "slash", "y": "z", "z": "y"}
        for char in text:
            self.key(mapping.get(char, char))
        self.key("ret")

    def __enter__(self):
        args, folder = self.args, self.folder
        self.serial.write_bytes(b"")
        shutil.copyfile(args.firmware / "OVMF_VARS_4M.fd", folder / "vars.fd")
        cmd = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4",
               "-m", "4096", "-display", "none", "-vga", "std", "-nic", "none",
               "-no-reboot", "-serial", f"file:{self.serial}",
               "-monitor", f"unix:{folder / 'mon'},server=on,wait=off",
               "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={args.firmware}/OVMF_CODE_4M.fd",
               "-drive", "if=pflash,format=raw,unit=1,file=vars.fd",
               "-drive", f"if=none,id=target,format=raw,cache=unsafe,file={self.disk}",
               "-device", "nvme,drive=target,serial=ntfs-resize,mdts=1",
               # QEMU's IDE drive often stops while the firmware loads the kernel (#2306).
               "-drive", f"if=none,id=cd,media=cdrom,readonly=on,file={args.iso}",
               "-device", "ahci,id=sata", "-device", "ide-cd,drive=cd,bus=sata.0,bootindex=1"]
        with (args.output / "qemu.log").open("wb") as log:
            self.vm = subprocess.Popen(cmd, cwd=folder, stdout=log, stderr=subprocess.STDOUT)
        try:
            self.wait(rb"\[UEFI\] Framebuffer:", 60)
            self.monitor = socket.socket(socket.AF_UNIX)
            self.monitor.settimeout(.05)
            self.monitor.connect(str(folder / "mon"))
            time.sleep(.4)
            self.key("n")
            self.wait(rb'Boot params: "[^"]*\bsetup\b[^"]*\bnogui\b')
            self.wait(rb"spawn: '/System/bin/neofetch'")
            time.sleep(2)
            self.enter("root")
            time.sleep(.3)
            self.enter("")
            time.sleep(.5)
            return self
        except BaseException:
            self.__exit__(None, None, None)
            raise

    def __exit__(self, *unused):
        if hasattr(self, "monitor"):
            self.monitor.close()
        if self.vm.poll() is None:
            self.vm.terminate()
        self.vm.wait(timeout=10)

    def check(self, cmd, marker, label):
        print(cmd, flush=True)
        self.enter(cmd)
        result = self.wait(rb"VOLUME (?:OK|ERROR|PLAN) [^\r\n]+")
        assert marker in result[0], result[0]
        time.sleep(.5)
        self.monitor.sendall(f"screendump {self.args.output / (label + '.ppm')}\n".encode())
        time.sleep(.15)
        try:
            self.monitor.recv(65536)
        except TimeoutError:
            pass


def exercise(args, folder):
    disk, payload, dirty_hash = fixture(folder, args.output)
    original_hash = digest(disk)
    with Setup(args, folder, disk) as guest:
        guest.check("fdisk resize sda2 16m --apply", b"VOLUME ERROR NTFS is dirty", "dirty")
        assert digest(disk) == original_hash
        guest.check("fdisk resize sda1 4m --apply", b"VOLUME ERROR NTFS cannot be shrunk", "too-small")
        assert digest(disk) == original_hash
        guest.enter("fdisk -l")
        row = guest.wait(rb"sda  [^\r\n]*  Disk  ([^\r\n]*)  #\d+[\s\S]*?sda1\s+2048\s+196608[^\r\n]*NTFS[^\r\n]*#(\d+)")
        time.sleep(1)  # until the shell reads keys again
        model = re.sub(r"[^A-Za-z0-9.]", "_", row[1].decode())
        identity = f"{int(row[2])}-0-0-{START}-{ORIGINAL}-{model}"
        guest.check(f"fdisk resize sda1 48m --expect {identity}",
                    b"VOLUME PLAN Resize sda1", "preview")
        assert digest(disk) == original_hash
        guest.check(f"fdisk resize sda1 48m --expect {identity} --apply",
                    b"VOLUME OK Resize sda1", "apply")
        resized = folder / "resized.img"
        partition_image(disk, resized, START, SHRUNK)
        with resized.open("rb") as f:
            primary = f.read(SECTOR)
            expected = (SHRUNK - 1) // primary[13] * primary[13]
            assert struct.unpack_from("<Q", primary, 40)[0] == expected
            f.seek(-SECTOR, 2)
            assert f.read(SECTOR) == primary
        # ntfsresize intentionally schedules chkdsk after a resize. The
        # host-only force flag allows checking allocated clusters and files.
        command(args.output / "resized-host-check.log", "ntfsresize", "--info", "--force", resized)
        copy = folder / "recovered.bin"
        with copy.open("wb") as out, (args.output / "ntfscat.log").open("wb") as log:
            subprocess.run(["ntfscat", "-f", resized, "/payload.bin"], stdout=out, stderr=log, check=True)
        assert digest(copy) == digest(payload)
        after_shrink = digest(disk)
        # An extent matching the old size can never name the resized volume.
        guest.check(f"fdisk resize sda1 40m --expect {identity} --apply",
                    b"VOLUME ERROR Selected volume changed", "stale")
        assert digest(disk) == after_shrink
        guest.check("fdisk create sda 49m 40m --apply", b"VOLUME OK", "new-partition")
    command(args.output / "sfdisk-verify.log", "sfdisk", "--verify", disk)
    table = json.loads(command(args.output / "sfdisk-json.log", "sfdisk", "--json", disk))["partitiontable"]
    parts = {p["start"]: p["size"] for p in table["partitions"]}
    assert parts == {START: SHRUNK, SECOND_START: SECOND_SIZE, START + SHRUNK: 40 * 2048}, parts
    second = folder / "second.img"
    partition_image(disk, second, SECOND_START, SECOND_SIZE)
    assert digest(second) == dirty_hash
    final = folder / "final.img"
    partition_image(disk, final, START, SHRUNK)
    assert digest(final) == digest(resized)
    print("PASS: NTFS resize preview, refusal, commit, file contents, sibling and freed extent verified", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--firmware", type=Path, default=Path("/usr/share/OVMF"))
    args = parser.parse_args()
    args.iso = args.iso.resolve(strict=True)
    args.output = args.output.resolve()
    args.firmware = args.firmware.resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=True)
    # Keep raw images private and clean them up even on failure. Only the
    # logs and screenshots remain for diagnosis.
    with tempfile.TemporaryDirectory(prefix="ntfs-resize-", dir=args.output) as folder:
        exercise(args, Path(folder))
