"""A small native program on top of the shared test disk, with a file server
on the host. The shared disk is never written."""

from http.server import BaseHTTPRequestHandler
from pathlib import Path
import subprocess

from download import REPO, guest_parser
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


# As QEMU presents them. In a PCI Express slot VirtIO has another number.
DEVICES = {"virtio-net-pci": ("1AF4:1000", "1AF4:1041"), "e1000e": ("8086:10D3",)}


def probe_parser(description):
    parser = guest_parser(description)
    parser.set_defaults(build=REPO / "build/common-base/clean")
    parser.add_argument("--work", type=Path, default=REPO / "build")
    parser.add_argument("--windows", type=Path, metavar="FOLDER",
                        help="Windows driver package for the adapter instead of the driver of anyOS")
    return parser


def check_driver(args, work):
    """The Windows driver has to be the one that was tested."""
    log = (work / "guest.serial").read_bytes()
    if args.windows and (b"NT driver: network adapter ready" not in log or b"built-in driver stays" in log
                         or b"driver gives up its device" in log):
        raise SystemExit("The Windows driver did not serve the adapter")


def windows_driver(folder, nic, work):
    """A driver package the user has chosen for this adapter"""
    choice = work / "install.conf"
    choice.write_text("".join(f"device={d}\n" for d in DEVICES[nic]))
    files = [choice, *(f for f in sorted(folder.iterdir()) if f.is_file())]
    return [(f, f"/System/Drivers/nt/test/{f.name}") for f in files]


def make_disk(args, work, source, program, files=(), **defines):
    obj, tool = work / "probe.o", work / program
    subprocess.run([
        "clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-mno-red-zone",
        "-I", REPO / "include", "-c", source, "-o", obj, *(f"-D{k}={v}" for k, v in defines.items()),
    ], check=True)
    subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary", obj, "-o", tool], check=True)
    base, disk = args.build.resolve(strict=True), work / "vm.qcow2"
    files = [(tool, f"/System/bin/{program}"), *files]
    if args.windows:
        files += windows_driver(args.windows, args.nic, work)
    if args.kernel:
        flat = work / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        files.append((flat, "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, flat)
    return disk
