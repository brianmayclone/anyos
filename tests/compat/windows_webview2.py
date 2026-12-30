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


def main():
    cli = parser()
    cli.add_argument("--runtime", required=True, type=Path, help="directory with msedgewebview2.exe")
    cli.add_argument("--loader", required=True, type=Path, help="Win64 WebView2Loader.dll")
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

    class LocalPages(Handler):
        def log_request(self, code, size="-"):
            if self.path.startswith("/bridge-"):
                visits.append((self.path, int(code)))

    with TemporaryDirectory(dir=args.output) as tmp, ThreadingHTTPServer(("127.0.0.1", 0), LocalPages) as server:
        work = Path(tmp)
        program = work / "bridge.exe"
        subprocess.run(["bash", Path(__file__).with_name("build-pe-webpage.sh"), program, "webview2"], check=True)
        drive = "/System/var/wxe/drive_c/"
        files = [(program, "/System/bin/bridge.exe"), (runtime, drive + "WebView2"),
                 (args.loader.resolve(strict=True), drive + "WebView2Loader.dll")]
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
