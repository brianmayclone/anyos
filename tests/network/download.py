"""Run native TCP download regression tests in an isolated x86-64 anyOS VM."""

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import threading
import time

REPO = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO / "tests/compat"))
from run import Guest

SIZE = 4 * 1024 * 1024
ROUNDS = 4


class Local(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in ("/0", "/1", "/2", "/3"):
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Length", str(len(self.server.payloads[0])))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(self.server.payloads[int(self.path[1])])


def make_disk(args, work, port, size=SIZE):
    root = work / "root"
    shutil.copytree(args.build / "sysroot", root, symlinks=True)
    # A shared base is read-only.
    subprocess.run(["chmod", "-R", "u+w", root], check=True)
    obj = work / "tcp.o"
    subprocess.run([
        "clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-mno-red-zone",
        "-I", REPO / "include", "-c", Path(__file__).with_suffix(".c"), "-o", obj,
        f"-DSERVER_PORT={port}", f"-DPAYLOAD_SIZE={size}", f"-DROUNDS={ROUNDS}",
    ], check=True)
    subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", root / "System/bin/tcpbench"], check=True)
    return pack_disk(args, work, root)


def pack_disk(args, work, root):
    disk = work / "probe.img"
    kernel = args.kernel or args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf"
    with (work / "mkimage.log").open("w") as log:
        subprocess.run([
            args.build / "buildsystem/mkimage", "--uefi", "--bootloader", args.build / "bootx64.efi",
            "--kernel", kernel, "--output", disk, "--image-size", "4096", "--sysroot", root,
        ], check=True, stdout=log)
    shutil.rmtree(root)
    return disk


def measure(args, disk, command="tcpbench", timeout=150, during=None, network="user", slot=False):
    """`slot` puts the adapter into a PCI Express slot, where it can be pulled."""
    log = disk.parent / "guest.serial"
    machine = ["-M", "q35", "-global", "ICH9-LPC.acpi-pci-hotplug-with-bridge-support=off",
               "-device", "pcie-root-port,id=socket0,chassis=1,slot=1,mem-reserve=8M"] if slot else []
    place = ",id=nic,bus=socket0" if slot else ""
    with tempfile.TemporaryDirectory() as tmp:
        path = str(Path(tmp) / "monitor")
        cmd = [
            args.qemu, "-enable-kvm", "-cpu", "host", "-m", "1024M", "-smp", str(args.smp), *machine,
            "-display", "none", "-vga", "std",
            "-drive", f"if=pflash,format=raw,readonly=on,file={args.ovmf}",
            "-drive", f"id=disk0,if=none,format={'qcow2' if disk.suffix == '.qcow2' else 'raw'},file={disk},snapshot=on,cache=unsafe",
            "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk0,bus=ahci0.0",
            "-netdev", f"{network},id=n0", "-device", f"{args.nic},netdev=n0{place}",
            "-no-reboot", "-serial", f"file:{log}",
            "-monitor", f"unix:{path},server=on,wait=off",
        ]
        with subprocess.Popen(cmd) as proc, socket.socket(socket.AF_UNIX) as sock:
            try:
                sock.settimeout(8)
                for _ in range(100):
                    if Path(path).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.connect(path)
                guest = Guest(proc, sock, log, False)
                guest.login(False)
                if during:
                    during(guest)
                return guest.command(command, timeout=timeout)
            finally:
                proc.terminate()
                proc.wait(10)


def guest_parser(description):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--build", type=Path, default=REPO / "build")
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--nic", choices=["virtio-net-pci", "e1000", "e1000e", "igb", "pcnet", "rtl8139"], default="virtio-net-pci")
    parser.add_argument("--smp", type=int, default=4)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    return parser


def main():
    parser = guest_parser(__doc__)
    parser.add_argument("--max-gaps", type=int, help="fail if local TCP gap count exceeds this limit")
    parser.add_argument("--mib", type=int, default=SIZE >> 20, help="size of each transfer")
    parser.add_argument("--work", type=Path, default=REPO / "build",
                        help="folder for the disk of the guest, /dev/shm for comparisons of speed")
    args = parser.parse_args()
    size = args.mib << 20
    work = Path(tempfile.mkdtemp(prefix="tcp-download-", dir=args.work))
    print("Logs in", work, flush=True)
    # Starts again after 16 MiB
    payload = bytes((p * 37 ^ p >> 8 ^ p >> 16) & 255 for p in range(min(size, 1 << 24)))
    payload = (payload * (size // len(payload) + 1))[:size]
    with ThreadingHTTPServer(("127.0.0.1", 0), Local) as server:
        server.payloads = [payload.translate(bytes(x ^ i for x in range(256))) for i in range(4)]
        disk = make_disk(args, work, server.server_port, size)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            out = measure(args, disk, timeout=150 + 4 * args.mib)
        finally:
            server.shutdown()
            disk.unlink()
    rows = re.findall(rb"TCPBENCH n=(\d+) err=(.) us=(\d+)", out)
    for n in (1, 4):
        values = [int(us) for peers, err, us in rows if int(peers) == n and err == b"0"]
        if len(values) != ROUNDS or min(values) <= 0:
            raise RuntimeError(f"Bad transfer or missing guest measurement: {rows}")
        rate = n * args.mib * 1000000 / statistics.median(values)
        print(f"{args.nic} smp={args.smp} peers={n} bytes={n * size} samples_us={values} median={rate:.2f} MiB/s")
    gaps = out.count(b"[tcp-gap]")
    print("TCP gaps", gaps, "recoveries", out.count(b"[tcp-recovered]"))
    if args.max_gaps is not None and gaps > args.max_gaps:
        raise RuntimeError("Too many gaps during local downloads")


if __name__ == "__main__":
    main()
