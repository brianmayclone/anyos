"""Build a small native program into a disk, with a file server on the host."""

from http.server import BaseHTTPRequestHandler
from pathlib import Path
import shutil
import subprocess

from download import REPO, pack_disk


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


def make_disk(args, work, source, program, **defines):
    root = work / "root"
    shutil.copytree(args.build / "sysroot", root, symlinks=True)
    # The shared base is read-only.
    subprocess.run(["chmod", "-R", "u+w", root], check=True)
    obj = work / "probe.o"
    subprocess.run([
        "clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-mno-red-zone",
        "-I", REPO / "include", "-c", source, "-o", obj, *(f"-D{k}={v}" for k, v in defines.items()),
    ], check=True)
    subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", root / "System/bin" / program], check=True)
    return pack_disk(args, work, root)
