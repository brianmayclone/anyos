#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the Win64 WebView2 test with a private fixed runtime and only a local HTTP server."""
import json
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check
from webpage_server import Handler, ThreadingHTTPServer


def check_control(guest, visits):
    def run(name, expected):
        output = guest.command(f"wxe run /system/bin/{name}.exe", timeout=180)
        exits = re.findall(rb"wxe run: process (\d+) exited with (\d+)\b", output)
        print(name, exits, visits, flush=True)
        check(len(exits) == 1 and int(exits[0][1]) == expected, f"Unexpected exit for {name}")
        return output

    first = run("webpage", 7)
    check(b"webpage: error 800c000d" in first, "Expected a runtime discovery failure")
    run("policy", 0)
    check(not visits, "Unexpected request before registration")
    second = run("webpage", 0)
    check(b"webpage: first page complete" in second, "Missing WebBrowser completion")
    expected = [("GET", "/start", 200), ("GET", "/leave", 200), ("GET", "/redirect", 302),
                ("GET", "/nowhere", 404), ("POST", "/form", 200)]
    # The control closes during the final navigation. Its GET can still reach the server.
    check(visits == expected or visits == expected + expected[:1], "Unexpected control requests")
    print("PASS WebBrowser discovery, redirect, error and form")


def main():
    cli = parser()
    cli.add_argument("--runtime", required=True, type=Path, help="directory with msedgewebview2.exe")
    cli.add_argument("--loader", required=True, type=Path, help="Win64 WebView2Loader.dll")
    cli.add_argument("--control", action="store_true", help="Also test WebBrowser before and after registration")
    cli.add_argument("--wxe", type=Path)
    cli.add_argument("--wxeui", type=Path)
    args = cli.parse_args()
    base = (args.image or ROOT / "clean" / DISK).resolve(strict=True).parent
    print("Guest base", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    runtime = args.runtime.resolve(strict=True)
    for name in ("msedgewebview2.exe", "EBWebView/x64/EmbeddedBrowserWebView.dll"):
        check((runtime / name).is_file(), f"Missing {name}")
    visits = []
    control_visits = []

    class LocalPages(Handler):
        def log_request(self, code, size="-"):
            if self.path.startswith("/bridge-"):
                visits.append((self.path, int(code)))
            elif self.path != "/favicon.ico":
                control_visits.append((self.command, self.path, int(code)))

    with TemporaryDirectory(dir=args.output) as tmp, ThreadingHTTPServer(("127.0.0.1", 0), LocalPages) as server:
        work = Path(tmp)
        drive = "/System/var/wxe/drive_c/"
        files = [(runtime, drive + "WebView2"), (args.loader.resolve(strict=True), drive + "WebView2Loader.dll")]
        probes = {"bridge": "webview2"}
        if args.control:
            probes.update(webpage="isolated", policy="policy")
        for name, kind in probes.items():
            program = work / f"{name}.exe"
            subprocess.run(["bash", Path(__file__).with_name("build-pe-webpage.sh"), program, kind], check=True)
            files.append((program, "/System/bin/" + program.name))
        for name in ("wxe", "wxeui"):
            if path := getattr(args, name):
                files.append((path.resolve(strict=True), "/System/bin/" + name))
        if args.kernel:
            flat = work / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
            files.append((flat, "/System/kernel.bin"))
        disk = work / "guest.qcow2"
        overlay(base, disk, files)
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, flat)
        args.netdev = f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:10.0.2.100:8795-cmd:nc -N 127.0.0.1 {server.server_port}"
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            with boot(args, disk, fresh=True, online=False) as guest:
                guest.command("wxe setup")
                if args.control:
                    check_control(guest, control_visits)
                output = guest.command("wxe run /system/bin/bridge.exe", timeout=300)
        finally:
            server.shutdown()
            thread.join()
    events = re.findall(rb"WV2 [^\r\n]+", output)
    print("Events", events, "requests", visits)
    check(visits == [("/bridge-start", 200), ("/bridge-hop", 302), ("/bridge-target", 200),
                     ("/bridge-missing", 404)], "Unexpected request sequence")
    check(events[-4:] == [b"WV2 pong", b"WV2 start 200", b"WV2 redirected 200", b"WV2 missing 404"],
          "Unexpected WebView2 events")
    check(re.findall(rb"wxe run: process \d+ exited with (\d+)\b", output) == [b"0"], "Probe failed")
    print("PASS WebView2 messages, navigation, redirect and 404")


if __name__ == "__main__":
    main()
