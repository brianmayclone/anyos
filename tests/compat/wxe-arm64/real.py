#!/usr/bin/env python3
"""Run local Windows ARM64 samples in a disposable anyOS desktop.

From the repo root: python3 -B tests/compat/wxe-arm64/real.py ../pe-samples bzip2
Omit program names for the four default tools. Keep "node" for the version
and arithmetic probes. Add node-fs, node-crypto, node-timer, node-worker,
node-child, node-exec, node-execfile, node-inherit, node-interfaces or node-http to run individual Node.js features.
Nothing from the samples directory
is executed on the host. Only serial, mkimage and failure screenshots survive.
"""
import argparse
import hashlib
from pathlib import Path
import re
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
DEPENDENCIES["git"] = ("libz-1", "libintl-8", "libpcre2-8-0", "libiconv-2", "libunwind")
DEPENDENCIES.update(gh=(), node=(), dotnet=(), openssl=("libssl-4-arm64", "libcrypto-4-arm64"))
DEPENDENCIES["curl"] = (
    "libcurl-4", "libbrotlicommon", "libbrotlidec", "libiconv-2", "libidn2-0",
    "libintl-8", "libpsl-5", "libssh2-1", "libunistring-5", "libz-1", "libzstd",
)
NODE_CASES = ("node-fs", "node-crypto", "node-timer", "node-worker", "node-child", "node-exec", "node-execfile", "node-inherit", "node-interfaces", "node-http")
TEST = Path("System/var/wxe/drive_c/test")
BUILD = Path("build/arm64")


def stage(work, args, prefix, payload, logs):
    folder = work / "add" / TEST
    folder.mkdir(parents=True)
    programs = dict.fromkeys("node" if case in NODE_CASES else case for case in args.programs)
    if any(case in NODE_CASES for case in args.programs):
        shutil.copyfile(Path(__file__).with_name("nodecheck.js"), folder / "nodecheck.js")
    if "node-exec" in args.programs:
        shutil.copyfile(args.fixtures / "wxe-cmd.exe", folder / "cmd.exe")
    if "node-fs" in args.programs:
        (folder / (prefix + "in.bin")).write_bytes(payload)
    for name in programs:
        for file in [name + ".exe", *(lib + ".dll" for lib in DEPENDENCIES[name])]:
            shutil.copyfile(args.samples / file, folder / file)
        if name == "git":
            shutil.copyfile(args.fixtures / "wxe-gitprobe.exe", folder / "wxe-gitprobe.exe")
            continue
        if name == "curl":
            shutil.copyfile(args.fixtures / "wxe-loopback.exe", folder / "wxe-loopback.exe")
            continue
        if name in ("gh", "node", "dotnet"):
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

    def windows(command, expected=0):
        print("wxe " + command, flush=True)
        guest.enter("wxe " + command)
        out = guest.finish_windows(expected, timeout=60)
        time.sleep(.65)
        return out

    for name in programs:
        src = prefix + name[:2]
        dst = src + "out"
        if name == "git":
            windows("wxe-gitprobe.exe", 42)
            print("PASS git init, add, commit, log and binary checkout", flush=True)
            continue
        if name == "curl":
            windows("wxe-loopback.exe", 42)
            print("PASS curl HTTP loopback and binary payload", flush=True)
        elif name == "openssl":
            if b"OpenSSL " not in windows("openssl.exe version"):
                raise RuntimeError("Missing version output")
            windows(f"openssl.exe dgst -sha256 -binary -out digest.bin {src}")
            windows("openssl.exe speed -seconds 1 -bytes 1024 sha256")
        elif name in NODE_CASES:
            feature = name.removeprefix("node-")
            extra = " " + prefix if feature == "fs" else ""
            out = windows(f"node.exe nodecheck.js {feature}{extra}")
            if f"WXE-NODE-OK {feature}".encode() not in out:
                raise RuntimeError(f"Missing Node.js {feature} result")
            if feature == "inherit" and b"WXE-CHILD 42" not in out:
                raise RuntimeError("Missing inherited child output")
            if feature == "crypto":
                print("PASS node-crypto SHA-256 known answer", flush=True)
                print("PASS node-crypto randomBytes", flush=True)
            elif feature != "fs":
                print(f"PASS {name}", flush=True)
        elif name == "node":
            if not re.search(rb"\bv\d+\.\d+\.\d+\b", windows("node.exe --version")):
                raise RuntimeError("Missing Node.js version")
            print("PASS node --version", flush=True)
            out = windows('node.exe -e "console.log(1234*5678)"')
            if not re.search(rb"(?<!\d)7006652(?!\d)", out):
                raise RuntimeError("Missing Node.js calculation result")
            print("PASS node -e calculation", flush=True)
        elif name == "gh":
            if b"gh version " not in windows("gh.exe --version"):
                raise RuntimeError("Missing version output")
            print("PASS gh --version", flush=True)
        elif name == "dotnet":
            # Only the launcher is staged. HostFxrMissingFailure is expected.
            out = windows("dotnet.exe --info", 0x80008083)
            if rb"Error: [C:\test\host\fxr] does not exist" not in out:
                raise RuntimeError("Missing hostfxr diagnostic")
            print("PASS dotnet launcher reports missing hostfxr", flush=True)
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
    choices = (*DEPENDENCIES, *NODE_CASES)
    parser.add_argument("programs", nargs="*", metavar="PROGRAM", help=", ".join(choices))
    parser.add_argument("--fixtures", type=Path, default=Path(".work/wxe-user"))
    parser.add_argument("--image", type=Path, default=BUILD / "anyos.img")
    parser.add_argument("--kernel", type=Path, default=BUILD / "kernel.elf")
    parser.add_argument("--logs", type=Path, default=Path("/tmp"), help="parent of a fresh log directory")
    args = parser.parse_args()
    args.programs = args.programs or list(DEFAULTS)
    if len(set(args.programs)) != len(args.programs) or set(args.programs) - set(choices):
        parser.error("Choose distinct programs from " + ", ".join(choices))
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
            if name == "node-fs":
                if read_file(disk, TEST / (prefix + "out.bin")) != payload[::-1]:
                    raise RuntimeError("Node.js binary file mismatch")
                print(f"PASS node-fs {len(payload)} bytes", flush=True)
            if name == "openssl":
                if read_file(disk, TEST / "digest.bin") != hashlib.sha256(payload).digest():
                    raise RuntimeError("SHA-256 mismatch")
                print("PASS OpenSSL version, SHA-256 and speed", flush=True)
            if name in ("bzip2", "xz", "brotli"):
                actual = read_file(disk, TEST / (prefix + name[:2] + "out"))
                if actual != payload:
                    raise RuntimeError(f"{name} roundtrip mismatch ({len(actual)} bytes)")
                print(f"PASS {name} roundtrip {len(actual)} bytes", flush=True)


if __name__ == "__main__":
    main()
