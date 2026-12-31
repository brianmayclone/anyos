#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Long web addresses from Windows programs arrive whole in the browser.

A server on the loopback of the host receives the page requests of Surf.
"""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import queue
import re
import subprocess
import tempfile
import time
from threading import Thread

from common_base import ROOT, overlay
from linux_gui import boot
from overlay_files import inject_esp_kernel
from run import check

LENGTHS = (235, 236, 239, 240, 512, 2083)
TOO_LONG = 2084


class Endpoint(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/page"):
            self.server.pages.put(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", "4")
        self.end_headers()
        self.wfile.write(b"test")

    def log_message(self, *args):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "clean")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--kernel", type=Path, help="kernel to test in place of the one in the base")
    parser.add_argument("--wxe", type=Path, help="wxe program to test in place of the one in the base")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    print("Guest base", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    failures = []
    with tempfile.TemporaryDirectory(dir=args.output) as tmp, HTTPServer(("127.0.0.1", 0), Endpoint) as server:
        server.pages = queue.Queue()
        Thread(target=server.serve_forever, daemon=True).start()
        work = Path(tmp)
        programs = {bits: work / f"page{bits}.exe" for bits in (64, 32)}
        subprocess.run(["bash", Path(__file__).with_name("build-pe-open-page.sh"), *programs.values()], check=True)
        files = [(program, f"/System/bin/{program.name}") for program in programs.values()]
        if args.wxe:
            files.append((args.wxe, "/System/bin/wxe"))
        disk = work / "guest.qcow2"
        overlay(base, disk, files)
        if args.kernel:
            inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel)
        with boot(args, disk, fresh=True, online=True) as guest:
            guest.command("wxe setup", 180, expected_status=0)
            for bits, program in programs.items():
                for call in "AW":
                    name = f"PE{bits} ShellExecute{call}"
                    start = f"http://10.0.2.2:{server.server_port}/page{bits}{call}"
                    lengths = ",".join(map(str, (*LENGTHS, TOO_LONG)))
                    # The browser takes the keyboard, so the whole line is
                    # typed before. Its end gives the keyboard back.
                    guest.enter(f"wxe run /system/bin/{program.name} {call} {lengths} {start}; sleep 15; killall Surf")
                    ended = guest.done.replace(b"code=0 ", rb"code=(\d+) ")
                    status = int(re.search(ended, guest.wait(ended, 60))[1])
                    guest.wait(ended, 60)  # sleep
                    guest.wait(ended, 30)  # killall
                    received = set()
                    while not server.pages.empty():
                        received.add(server.pages.get())
                    path = start[start.index("/page"):]
                    wanted = {path + "a" * (length - len(start) - 3) + "END" for length in LENGTHS}
                    for length, page in zip(LENGTHS, sorted(wanted, key=len)):
                        print("PASS" if page in received else "FAIL", name, length, flush=True)
                    if status or received != wanted:
                        failures.append(name)
                        print("FAIL", name, "status", status, "received", sorted(map(len, received)), flush=True)
                        guest.screenshot(f"fail-{bits}{call}")
                    time.sleep(1)
            check(server.pages.empty(), "a refused address reached the browser")
            guest.screenshot("end")
        server.shutdown()
    check(not failures, f"{len(failures)} failed")


if __name__ == "__main__":
    main()
