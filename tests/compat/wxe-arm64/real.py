#!/usr/bin/env python3
"""Run local Windows ARM64 samples in a disposable anyOS desktop.

From the repo root: python3 -B tests/compat/wxe-arm64/real.py ../pe-samples bzip2
Omit the program names to try all four. Nothing from the samples directory
is executed on the host. Only serial, mkimage and failure screenshots survive.
"""
import argparse
from pathlib import Path
import secrets
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import image

DEPENDENCIES = {
    "bzip2": ("libbz2-1",),
    "xmlwf": ("libexpat-1",),
    "xz": ("liblzma-5", "libintl-8", "libiconv-2"),
    "brotli": ("libbrotlienc", "libbrotlidec", "libbrotlicommon"),
}
DEFAULTS = tuple(DEPENDENCIES)
DEPENDENCIES.update(gh=(), dotnet=())
TEST = Path("System/var/wxe/drive_c/test")
BUILD = Path("build/arm64")


def stage(work, args, prefix, payload, logs):
    folder = work / "add" / TEST
    folder.mkdir(parents=True)
    for name in args.programs:
        for file in [name + ".exe", *(lib + ".dll" for lib in DEPENDENCIES[name])]:
            shutil.copyfile(args.samples / file, folder / file)
        if name in ("gh", "dotnet"):
            continue
        if name == "xmlwf":
            (folder / "good.xml").write_bytes(b'<?xml version="1.0"?><doc><item id="1">A &amp; B</item></doc>\n')
        else:
            (folder / (prefix + name[:2])).write_bytes(payload)

    disk = work / "test.img"
    shutil.copyfile(args.image, disk)
    size, remain = divmod(disk.stat().st_size, 1 << 20)
    if remain or not size:
        raise ValueError("Expected an anyOS raw image with a whole number of MiB")
    with (logs / "mkimage.log").open("wb") as log:
        subprocess.run([(BUILD / "tools/mkimage").resolve(), "--arm64", "--image-size", str(size),
                        "--sysroot", "add", "--output", disk.name], cwd=work, check=True,
                       stdout=log, stderr=subprocess.STDOUT)
    return disk


def read_file(disk, path):
    """Read a small file on mkimage's ARM64 exFAT partition, without mounting it."""
    with disk.open("rb") as f:
        start = 2048 * 512

        def read(offset, length):
            f.seek(start + offset)
            data = f.read(length)
            if len(data) != length:
                raise ValueError("Short read from guest disk")
            return data

        boot = read(0, 512)
        if boot[3:11] != b"EXFAT   " or boot[108] != 9 or boot[109] > 11:
            raise ValueError("Unexpected anyOS ARM64 disk layout")
        fat, _, heap, clusters, root = struct.unpack_from("<5I", boot, 80)
        size = 512 << boot[109]

        def contents(first, length=None, contiguous=False):
            data = bytearray()
            seen = set()
            while length is None or len(data) < length:
                if not 2 <= first < clusters + 2 or first in seen or len(data) >= 8 << 20:
                    raise ValueError(f"Bad or oversized chain for {path}")
                seen.add(first)
                data.extend(read(heap * 512 + (first - 2) * size, size))
                if contiguous:
                    first += 1
                else:
                    first, = struct.unpack("<I", read(fat * 512 + first * 4, 4))
                    if first >= 0xfffffff8:
                        break
            if length is not None and len(data) < length:
                raise ValueError(f"Truncated chain for {path}")
            return data[:length]

        data = contents(root)
        for part in path.parts:
            for i in range(0, len(data) - 63, 32):
                if data[i] != 0x85 or data[i + 32] != 0xc0:
                    continue
                stream = data[i + 32:i + 64]
                end = i + 32 * (1 + data[i + 1])
                name = b"".join(data[j+2:j+32] for j in range(i+64, min(end, len(data)), 32)
                                if data[j] == 0xc1)
                if name[:stream[3]*2].decode("utf-16le").casefold() == part.casefold():
                    first, length = struct.unpack_from("<IQ", stream, 20)
                    valid, = struct.unpack_from("<Q", stream, 8)
                    data = contents(first, length, stream[1] & 2)
                    if valid < length:
                        data[valid:] = bytes(length - valid)
                    break
            else:
                raise FileNotFoundError(f"{path} on temporary guest disk")
        return bytes(data)


def exercise(guest, programs, prefix):
    # Reuse the stock UID 1000 desktop and Terminal setup without the synthetic PEs.
    original = image.PROGRAMS
    try:
        image.PROGRAMS = ()
        image.desktop(guest)
    finally:
        image.PROGRAMS = original

    def windows(command):
        print("wxe " + command, flush=True)
        guest.enter("wxe " + command)
        out = guest.finish_windows(0, timeout=60)
        time.sleep(.65)
        return out

    for name in programs:
        src = prefix + name[:2]
        dst = src + "out"
        if name == "gh":
            if b"gh version " not in windows("gh.exe --version"):
                raise RuntimeError("Missing version output")
            print("PASS gh --version", flush=True)
        elif name == "dotnet":
            windows("dotnet.exe --info")
            print("PASS dotnet --info", flush=True)
        elif name == "xmlwf":
            windows("xmlwf.exe good.xml")
            print("PASS xmlwf valid XML", flush=True)
        elif name == "brotli":
            windows(f"brotli.exe -q 2 -o {dst}.br {src}")
            windows(f"brotli.exe -d -o {dst} {dst}.br")
        else:
            suffix, flags = (".bz2", "-1") if name == "bzip2" else (".xz", "-T1 -0")
            windows(f"{name}.exe -k {flags} {src}")
            # Never decompress onto the input. A no-op cannot masquerade as success.
            guest.command(f"mv {src}{suffix} {dst}{suffix}")
            windows(f"{name}.exe -d -k {dst}{suffix}")
    # CloseHandle commits the files. The minimal ARM64 image has no sync utility.


def boot(work, kernel, logs, programs, prefix):
    # Write only the temporary copy so it can be checked after QEMU exits.
    args = ["qemu-system-aarch64", "-M", "virt,gic-version=3", "-cpu", "max",
            "-m", "1G", "-smp", "4", "-kernel", kernel.resolve(), "-device", "virtio-gpu-device",
            "-device", "virtio-keyboard-device", "-device", "virtio-mouse-device",
            "-drive", "if=none,id=d0,file=test.img,format=raw",
            "-device", "virtio-blk-device,drive=d0", "-display", "none", "-nic", "none",
            "-monitor", "unix:mon,server=on,wait=off", "-serial", "file:serial", "-no-reboot"]
    serial = work / "serial"
    with subprocess.Popen(args, cwd=work) as proc, socket.socket(socket.AF_UNIX) as monitor:
        try:
            monitor.settimeout(10)
            for _ in range(100):
                if (work / "mon").exists() or proc.poll() is not None:
                    break
                time.sleep(.1)
            monitor.connect(str(work / "mon"))
            guest = image.Guest(proc, monitor, serial, True)
            try:
                exercise(guest, programs, prefix)
            except Exception:
                try:
                    guest.send("screendump failure.ppm")
                except (OSError, RuntimeError):
                    pass
                raise
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
            for item in (serial, work / "failure.ppm"):
                if item.exists():
                    shutil.copyfile(item, logs / item.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("samples", type=Path)
    parser.add_argument("programs", nargs="*", metavar="PROGRAM", help=", ".join(DEPENDENCIES))
    parser.add_argument("--image", type=Path, default=BUILD / "anyos.img")
    parser.add_argument("--kernel", type=Path, default=BUILD / "kernel.elf")
    parser.add_argument("--logs", type=Path, default=Path("/tmp"), help="parent of a fresh log directory")
    args = parser.parse_args()
    args.programs = args.programs or list(DEFAULTS)
    if len(set(args.programs)) != len(args.programs) or set(args.programs) - DEPENDENCIES.keys():
        parser.error("Choose distinct programs from " + ", ".join(DEPENDENCIES))
    repo = Path(__file__).resolve().parents[3]
    if args.logs.resolve().is_relative_to(repo):
        parser.error("Keep logs outside the repository")
    args.logs.mkdir(parents=True, exist_ok=True)
    logs = Path(tempfile.mkdtemp(prefix="wxe-real-log-", dir=args.logs.resolve()))
    print("Logs:", logs, flush=True)
    prefix = secrets.token_hex(2)
    payload = secrets.token_bytes(32) + bytes(range(256)) * 20 + b"\r\n\x1a\x00"
    with tempfile.TemporaryDirectory(prefix="wxe-real-", dir="/tmp") as tmp:
        work = Path(tmp)
        disk = stage(work, args, prefix, payload, logs)
        boot(work, args.kernel, logs, args.programs, prefix)
        for name in args.programs:
            if name in ("bzip2", "xz", "brotli"):
                actual = read_file(disk, TEST / (prefix + name[:2] + "out"))
                if actual != payload:
                    raise RuntimeError(f"{name} roundtrip mismatch ({len(actual)} bytes)")
                print(f"PASS {name} roundtrip {len(actual)} bytes", flush=True)


if __name__ == "__main__":
    main()
