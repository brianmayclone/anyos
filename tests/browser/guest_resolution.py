#!/usr/bin/env python3
"""Compare painted @media rules and fresh matchMedia queries on one Surf page."""
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import time

from PIL import Image

from density_probe import REFERENCE
from guest_callback_history import run_fixture
from guest_frame_density import bounds
from guest_navigation import boot, capture, check, pointer
from guest_scaled_detail import region
from linux_gui import parser

COLORS = {100: (209, 69, 23), 150: (24, 153, 85), 200: (98, 59, 129)}
PAGE = b"""<!doctype html><title>Resolution</title>
<style>
body { margin:8px; background:white }
div { width:80px; height:32px }
#sample { background:#115bb7 }
#result { background:#d14517 }
@media (min-resolution: 144dpi) { #result { background:#189955 } }
@media (min-resolution: 2dppx) { #result { background:#623b81 } }
</style>
<div id="sample"></div><div id="result"></div>
<script>
let phase = 0;
document.getElementById("sample").onclick = function() {
    setTimeout(function() {
        const values = [++phase, window.devicePixelRatio,
            matchMedia("(min-resolution: 144dpi)").matches,
            matchMedia("(resolution: 1.5dppx)").matches,
            matchMedia("(min-resolution: 2dppx)").matches];
        fetch("/probe/" + values.join("/"));
    }, 100);
};
</script>"""


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        self.server.visits.append(self.path)
        if self.path == "/first":
            body, mime = PAGE, "text/html"
        elif self.path.startswith("/probe/"):
            body, mime = b"ok", "text/plain"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    failed = []
    with boot(args, args.image, fresh=True, cpus=3, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        for phase, scale in enumerate((100, 150, 200, 100), 1):
            if phase > 1:
                guest.key("alt-tab")
                time.sleep(1)
                guest.enter("/System/bin/menuprobe")
                time.sleep(2)
                guest.key({100: "1", 150: "2", 200: "3"}[scale])
                time.sleep(2)
                guest.key("alt-f4")
                time.sleep(1)
                guest.key("alt-tab")
                time.sleep(1)
            mouse((810, 475))
            tag = f"resolution-{phase}-{scale}"
            deadline = time.monotonic() + 20
            while True:
                time.sleep(.5)
                capture(guest, tag)
                with Image.open(args.output / (tag + ".png")) as screen:
                    frame = screen.convert("RGB")
                button = bounds(frame, REFERENCE)
                if button and button[2:] == (80 * scale // 100, 32 * scale // 100):
                    break
                check(time.monotonic() < deadline, f"{tag} missing scaled control, got {button}")
            # Read the entire swatch before the click can trigger another style pass.
            swatch = region(frame, button[:2], scale, 32, 80, 32)
            pixels = swatch.getextrema()
            if pixels != tuple((channel, channel) for channel in COLORS[scale]):
                failed.append(tag + "-css")
            start = len(server.visits)
            mouse((button[0] + 20, button[1] + 12), "left-down", "left-up", (810, 475))
            deadline = time.monotonic() + 6
            while len(server.visits) == start and time.monotonic() < deadline:
                time.sleep(.1)
            reports = server.visits[start:]
            flags = "/".join(str(v).lower() for v in (scale >= 150, scale == 150, scale >= 200))
            if reports != [f"/probe/{phase}/{scale / 100:g}/{flags}"]:
                failed.append(tag + "-js")
            print(tag, "CSS", pixels, "JS", reports, flush=True)
    check(server.visits.count("/first") == 1, f"Unexpected navigation {server.visits}")
    check(not failed, f"Resolution mismatches at {failed}")
    print("PASS resolution media queries in CSS and JS across live desktop scale changes")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--menuprobe", required=True, type=Path)
    run_fixture(Site, exercise, cli=cli,
                extra_files=lambda args: [(args.menuprobe.resolve(strict=True), "/System/bin/menuprobe")])
