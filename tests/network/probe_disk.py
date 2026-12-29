"""A small native program on top of the shared test disk, with a file server
on the host. The shared disk is never written."""

from http.server import BaseHTTPRequestHandler
from pathlib import Path
import subprocess

from download import REPO
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel


def pattern(size):
    return bytes((p * 37 ^ p >> 8 ^ p >> 16) & 255 for p in range(size))


class Files(BaseHTTPRequestHandler):
    """/b is big, everything else small."""
    BIG = pattern(4 * 1024 * 1024)

    def do_GET(self):
        body = self.BIG if self.path == "/b" else self.BIG[:64]
        try:
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)
        except OSError:
            pass  # The program was ended.

    def log_message(self, *_):
        pass


def make_disk(args, work, source, program, files=(), **defines):
    obj, tool = work / "probe.o", work / program
    subprocess.run([
        "clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-mno-red-zone",
        "-I", REPO / "include", "-c", source, "-o", obj, *(f"-D{k}={v}" for k, v in defines.items()),
    ], check=True)
    subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary", obj, "-o", tool], check=True)
    base, disk = args.build.resolve(strict=True), work / "vm.qcow2"
    files = [(tool, f"/System/bin/{program}"), *files]
    if args.kernel:
        flat = work / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        files.append((flat, "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, flat)
    return disk
