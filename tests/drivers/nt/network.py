#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Send data both ways through an unmodified Windows network driver in a VM (Linux/KVM, OVMF).

    python3 tests/drivers/nt/network.py --driver netkvm.sys --kernel KERNEL.elf --output DIR

netkvm.sys of virtio-win takes the network card from the built-in driver. The
guest loads random data from this computer and sends it back. Both have to
be equal, and the built-in driver must not have taken over.
"""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import subprocess
import sys
import threading
import time

REPO = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO / "tests/compat"))
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

CONF = """service=netkvm
image=netkvm.sys
class=ndis
replace=yes
match=1AF4:1000
match=1AF4:1041
"""
DATA = os.urandom(64 << 20)
returned = []


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", str(len(DATA)))
        self.end_headers()
        self.wfile.write(DATA)

    def do_PUT(self):
        returned.append(self.rfile.read(int(self.headers["Content-Length"])))
        self.send_response(200)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *_):
        pass


def compute(guest, programs):
    """Threads of the driver have to get their turn beside them."""
    for _ in range(programs):
        guest.enter("yes > /dev/null &")
        time.sleep(1)


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--driver", type=Path, required=True)
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/clean")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--programs", type=int, default=0, help="so many compute meanwhile, without a pause")
    args = cli.parse_args()
    work = args.output.resolve()
    work.mkdir(parents=True, exist_ok=True)
    disk = work / "vm.qcow2"
    disk.unlink(missing_ok=True)
    (work / "driver.conf").write_text(CONF)
    folder = "/System/Drivers/nt/netkvm/"
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    base = args.base.resolve(strict=True)
    overlay(base, disk, [(work / "driver.conf", folder + "driver.conf"), (args.driver, folder + "netkvm.sys"),
                         (flat, "/System/kernel.bin")])
    inject_esp_kernel(base / DISK, disk, flat)
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://10.0.2.2:{server.server_port}/data"
    boot = argparse.Namespace(output=work, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              netdev="user,id=n0")
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "Windows network driver"
    try:
        with linux_gui.boot(boot, disk) as guest:
            compute(guest, args.programs)
            for _ in range(6):
                guest.command(f"curl -s -o /tmp/data {url}", 120)
                guest.command(f"curl -s -T /tmp/data {url}", 120)
    finally:
        disk.unlink(missing_ok=True)
        log = (work / "verify.log").read_bytes()
        for line in log.splitlines():
            if b"NT driver" in line:
                print("  ", line.decode(errors="replace"))
    linux_gui.check(b"NT driver: network adapter ready" in log, "the Windows driver did not start")
    for text in (b"built-in driver stays", b"serves its device again", b"NT driver: exception"):
        linux_gui.check(text not in log, f"unexpected {text.decode()}")
    linux_gui.check(len(returned) == 6 and all(r == DATA for r in returned), "data changed on the way")
    print(f"PASS {len(returned)} times {len(DATA) >> 20} MiB in both directions", flush=True)


if __name__ == "__main__":
    main()
