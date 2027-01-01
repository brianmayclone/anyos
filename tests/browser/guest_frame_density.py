#!/usr/bin/env python3
"""Compare a live iframe's script readings, image requests and pixels at desktop scale changes."""
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import time

from PIL import Image, ImageChops

from density_probe import COLORS, REFERENCE, candidate
from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from linux_gui import parser

PARENT = """<!doctype html><title>Frame density</title>
<style>body{margin:8px;background:white}
#sample{width:80px;height:32px;background:#115bb7}
iframe{display:block;width:220px;height:88px;border:0}</style>
<div id="sample"></div>
<iframe id="child" width="220" height="88" src="/@N@/frame"></iframe>
<script>
let phase = 0;
document.getElementById("sample").onclick = function() {
    setTimeout(function() {
        let reading = "missing";
        try {
            reading = document.getElementById("child").contentWindow.measureDensity();
        } catch (e) {}
        fetch("/probe/@N@/" + (++phase) + "/" + window.devicePixelRatio + "/" + reading);
    }, 100);
};
</script>"""

CHILD = """<!doctype html><title>Child</title>
<body style="margin:8px;background:white">
<img id="picture" src="/@N@/one.png" srcset="/@N@/one.png 1x, /@N@/two.png 2x"
     style="display:block;width:48px;height:32px">
<script>
window.measureDensity = function() {
    const image = document.getElementById("picture");
    const src = image.currentSrc;
    const selected = src === location.origin + "/@N@/one.png" ? 1 :
                     src === location.origin + "/@N@/two.png" ? 2 : 0;
    const box = image.getBoundingClientRect();
    return [window.devicePixelRatio, selected, box.width, box.height].join("/");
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
        visits = self.server.visits
        visits.append(self.path)
        n = visits.count("/first")
        mime = "text/html"
        if self.path == "/first":
            body = PARENT.replace("@N@", str(n)).encode()
        elif self.path == f"/{n}/frame":
            body = CHILD.replace("@N@", str(n)).encode()
        elif self.path in (f"/{n}/one.png", f"/{n}/two.png"):
            mime = "image/png"
            body = candidate(1 if self.path.endswith("/one.png") else 2)
        elif self.path.startswith("/probe/"):
            body, mime = b"ok", "text/plain"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def bounds(frame, color):
    diff = ImageChops.difference(frame, Image.new("RGB", frame.size, color))
    red, green, blue = diff.split()
    mask = ImageChops.lighter(red, ImageChops.lighter(green, blue)).point([255] + [0] * 255)
    rect = mask.getbbox()
    if rect:
        x, y, right, bottom = rect
        if mask.histogram()[255] == (right - x) * (bottom - y):
            return x, y, right - x, bottom - y
    return None


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    failed = []
    with boot(args, args.image, fresh=True, cpus=3, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        trial = 1
        for mode, scale in (("start", 100), ("live", 150), ("reload", 150),
                            ("live", 200), ("reload", 200), ("live", 100), ("reload", 100)):
            if mode == "live":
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
            else:
                if mode == "reload":
                    trial += 1
                    guest.key("ctrl-r")
                phase = 0
            phase += 1
            tag = f"{mode}-{scale}"
            want = 1 if scale == 100 else 2
            target = f"/{trial}/" + ("one.png" if want == 1 else "two.png")
            mouse((810, 475))
            deadline = time.monotonic() + 20
            while True:
                time.sleep(.5)
                capture(guest, tag)
                with Image.open(args.output / (tag + ".png")) as screen:
                    frame = screen.convert("RGB")
                button = bounds(frame, REFERENCE)
                samples = {d: box[2:] for d, rgb in COLORS.items() if (box := bounds(frame, rgb))}
                if (button and button[2:] == (80 * scale // 100, 32 * scale // 100)
                        and f"/{trial}/frame" in server.visits and target in server.visits
                        and want in samples):
                    break
                if time.monotonic() >= deadline:
                    break
            check(button is not None, f"{tag} missing parent control, requests {server.visits}")
            start = len(server.visits)
            mouse((button[0] + 20, button[1] + 12), "left-down", "left-up", (810, 475))
            prefix = f"/probe/{trial}/{phase}/"
            deadline = time.monotonic() + 6
            while True:
                reports = [v for v in server.visits[start:] if v.startswith(prefix)]
                if reports or time.monotonic() >= deadline:
                    break
                time.sleep(.1)
            ratio = f"{scale/100:g}"
            expected = prefix + f"{ratio}/{ratio}/{want}/48/32"
            requests = [v for v in server.visits if v.startswith(f"/{trial}/")]
            previous = f"/{trial}/" + ("one.png" if scale == 150 else "two.png")
            wanted = [f"/{trial}/frame", target]
            if mode == "live" and previous != target:
                wanted.insert(1, previous)
            # Ignore a single edge pixel blended against the frame background.
            size = samples.get(want, (0, 0))
            checks = {
                "reference": button[2:] == (80 * scale // 100, 32 * scale // 100),
                "child pixels": len(samples) == 1 and abs(size[0] - 48 * scale // 100) <= 2
                                and abs(size[1] - 32 * scale // 100) <= 2,
                "JS": reports == [expected],
                "requests": requests == wanted and server.visits.count("/first") == trial,
            }
            errors = [name for name, ok in checks.items() if not ok]
            print(tag, "reference", button, "image", samples, "JS", reports,
                  "requests", requests, "errors", errors, flush=True)
            if errors:
                failed.append(tag)
    check(not failed, f"Frame density mismatches at {failed}")
    print("PASS same-origin frame density, currentSrc, CSS size, pixels and requests")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--menuprobe", required=True, type=Path)
    run_fixture(Site, exercise, cli=cli,
                extra_files=lambda args: [(args.menuprobe.resolve(strict=True), "/System/bin/menuprobe")])
