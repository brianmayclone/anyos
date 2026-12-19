#!/usr/bin/env python3
"""Verify cold DNS and concurrent native TCP streams during a real LXE install."""
import argparse
import json
import os
from pathlib import Path
import re
import socketserver
import statistics
import subprocess
import tempfile
import threading
import time

from common_base import ROOT, overlay
from linux_gui import boot
from run import check

HERE = Path(__file__).resolve().parent


class Payload(socketserver.BaseRequestHandler):
    def handle(self):
        self.request.settimeout(20)
        try:
            while seed := self.request.recv(1):
                if seed[0] >= len(self.server.data):
                    return
                self.request.sendall(self.server.data[seed[0]])
        except (ConnectionError, TimeoutError):
            # The persistent client stops with the disposable VM.
            return


class Server(socketserver.ThreadingTCPServer):
    request_queue_size = 32
    daemon_threads = True


def compile_clients(port, work):
    for name in ("netload", "keep"):
        flags = ["-DPERSISTENT"] if name == "keep" else []
        subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                        "-mno-red-zone", "-I", HERE.parents[1] / "include", f"-DPROBE_PORT={port}",
                        *flags, "-c", HERE / "native-tcp-load.c", "-o", work / "probe.o"], check=True)
        subprocess.run(["ld.lld", "-T", HERE.parents[1] / "libs/stdlib/link.ld", "--oformat=binary",
                        work / "probe.o", "-o", work / name], check=True)
        yield work / name, "/System/bin/" + name


def background(guest, command):
    keys = {" ": "spc", ".": "dot", "/": "shift-7", "-": "slash", "y": "z", "z": "y"}
    for c in command + " ":
        guest.key(keys.get(c, c))
    guest.key("shift-6")  # & on the guest keyboard
    guest.key("ret")


def trial(guest):
    guest.enter("netload")
    output = guest.wait(rb"(?:TCP_OK|NET_FAIL) \d{8}", 40)
    check(b"NET_FAIL" not in output and b"DNS_OK" in output, f"network error in {guest.log}")
    time.sleep(.8)


def exercise(guest, slack):
    background(guest, "keep")
    guest.wait(rb"KEEP_OK \d{8}", 30)
    trial(guest)
    background(guest, "lxe desktop-install slack-desktop /slack.deb" if slack else
               "lxe apt install -y xterm adwaita-icon-theme libllvm15")
    spawn = rb"spawn: '/System/bin/lxe' -> T(\d+) "
    tid = re.search(spawn, guest.wait(spawn, 30))[1]
    finished = rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(\d+) "
    deadline = time.monotonic() + 600
    while True:
        trial(guest)
        log = guest.log.read_bytes()
        done = re.search(finished, log)
        if done:
            check(done[1] == b"0", f"installation failed in {guest.log}")
            break
        check(time.monotonic() < deadline, "installation timed out")
    for _ in range(4):
        trial(guest)
    log = guest.log.read_bytes()
    check(b"NET_FAIL" not in log, f"stream failure in {guest.log}")
    start = re.search(spawn, log).start()
    unpack = log.find(b"Unpacking ", start)
    check(start < unpack < done.start(), "expected an actual unpack phase")
    for phase, part in zip(("before", "download", "unpack", "after"),
                           (log[:start], log[start:unpack], log[unpack:done.start()], log[done.end():])):
        for marker in (b"DNS_OK", b"TCP_OK", b"KEEP_OK"):
            values = [int(x) for x in re.findall(marker + rb" (\d{8})", part)]
            check(values, f"no {marker!r} sample in {phase}")
            print(phase, marker.decode(), len(values), "rounds, median ms", statistics.median(values),
                  "max ms", max(values))
    print("PASS native TCP and DNS during installation")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "current")
    parser.add_argument("--output", type=Path, default=Path("build/compat-tcp-install"))
    parser.add_argument("--slack-deb", type=Path, help="use a matching official local Slack package")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    base = args.base.resolve(strict=True)
    print("LXE baseline", json.loads((base / "manifest.json").read_text())["commit"])
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE TCP/Parallel downloads")
    with tempfile.TemporaryDirectory(dir=args.output) as tmp, Server(("127.0.0.1", 0), Payload) as server:
        server.data = [bytes((i * 13 + k + (k >> 8) + (k >> 16)) & 255 for k in range(512 * 1024))
                       for i in range(8)]
        files = list(compile_clients(server.server_address[1], Path(tmp)))
        if args.slack_deb:
            files.append((args.slack_deb.resolve(strict=True), "/slack.deb"))
        disk = Path(tmp) / "test.qcow2"
        overlay(base, disk, files)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with boot(args, disk, online=True, fresh=True) as guest:
                exercise(guest, args.slack_deb)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
