#!/usr/bin/env python3
"""Change desktop scale during a held form POST. Run one fresh guest per case."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
from pathlib import Path
import json
import re
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, pointer
from common_base import DISK, overlay
from linux_gui import parser
from density_probe import REFERENCE, rectangle
from return_log import check_return_log

ROOT = Path(__file__).resolve().parents[2]
CASES = {"empty": (1, 2, 503), "binary": (2, 1, 502), "replace": (1, 2, 200)}
COLORS = {"/e1.png": (209, 69, 23), "/e2.png": (24, 153, 85),
          "/l1.png": (184, 71, 160), "/l2.png": (21, 148, 183),
          "/new.png": (176, 118, 47)}
PAGE = """<!doctype html><meta charset="utf-8"><title>Scale during POST</title>
<style>body{margin:12px;background:white}
#box{width:80px;height:40px;background:#115bb7}
form{position:absolute;left:120px;top:12px;margin:0}
button{width:110px;height:40px}
img{display:block;margin-top:8px}</style>
<div id="box"></div>
<form action="/submit" method="post"><input type="hidden" name="sample" value="one">
<button type="submit">Submit</button></form>
<img id="e" loading="eager" src="/e1.png" srcset="/e1.png 1x, /e2.png 2x">
<img id="l" loading="lazy" src="/l1.png" srcset="/l1.png 1x, /l2.png 2x">
<script>
const box = document.getElementById("box");
let phase = 0;
box.onclick = () => setTimeout(() => {
    const rect = box.getBoundingClientRect();
    const values = [++phase, window.devicePixelRatio, rect.width, rect.height];
    for (const id of ["e", "l"]) {
        const image = document.getElementById(id);
        const drawn = image.getBoundingClientRect();
        const src = image.currentSrc;
        const chosen = src === location.origin + "/" + id + "1.png" ? 1 :
                       src === location.origin + "/" + id + "2.png" ? 2 : 0;
        values.push(chosen, +image.complete, image.naturalWidth, image.naturalHeight,
                    drawn.width, drawn.height);
    }
    console.log("post-density " + values.join(" "));
}, 100);
</script>"""
NEW = """<!doctype html><body style="margin:12px;background:white">
<div id="box" style="width:80px;height:40px;background:#115bb7"></div>
<img src="/new.png" style="display:block;margin-top:8px">
<script>document.getElementById("box").onclick = () =>
setTimeout(() => console.log("post-replaced " + window.devicePixelRatio), 100);</script>"""


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, mime, body):
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if body:
            self.wfile.write(body)

    def do_GET(self):
        if self.path == "/favicon.ico":
            return self.reply(204, "text/plain", b"")
        self.server.visits.append(self.path)
        if self.path == "/first":
            return self.reply(200, "text/html", PAGE.encode())
        if self.path not in COLORS:
            return self.send_error(404)
        d = 2 if self.path.endswith("2.png") else 1
        data = BytesIO()
        Image.new("RGB", (48*d, 32*d), COLORS[self.path]).save(data, "PNG")
        self.reply(200, "image/png", data.getvalue())

    def do_POST(self):
        data = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.visits.append(("POST", self.path, data))
        self.server.start = time.monotonic()
        self.server.started.set()
        status = self.server.status
        mime, body = {
            200: ("text/html", NEW.encode()),
            502: ("application/octet-stream", b"\x00\x01\x02"),
            503: ("text/plain", b""),
        }[status]
        # Keep the header block incomplete during the desktop switch. Surf
        # times out after five seconds without data, including on loopback.
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.flush_headers()
        for step in range(8):
            if self.server.release.wait(2):
                break
            self.send_header("X-Test-Step", str(step))
            self.flush_headers()
        else:
            self.server.expired = True
            return
        self.end_headers()
        if body:
            self.wfile.write(body)


def exercise(args, server, disk):
    old, new, status = CASES[args.case]
    server.status = status
    server.started, server.release = threading.Event(), threading.Event()
    server.visits, server.expired = [], False
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def frame(tag):
            capture(guest, tag)
            with Image.open(args.output / (tag + ".png")) as im:
                return im.convert("RGB")

        def point(im):
            x, y = next((x, y) for y in range(90, 530) for x in range(420)
                        if im.getpixel((x, y)) == REFERENCE)
            return x+15, y+15

        def inspect(tag, density, phase):
            im = frame(tag)
            rgb = {path: rectangle(im, color) for path, color in COLORS.items()}
            ref = rectangle(im, REFERENCE)
            pos = point(im)
            start = guest.log.stat().st_size
            mouse(pos, "left-down", "left-up", (800, 435))
            time.sleep(1)
            lines = re.findall(rb"\[surf-js\] (post-(?:density|replaced) [^\r\n]+)", guest.log.read_bytes()[start:])
            print(tag, "reference", ref, "tiles", rgb, "JS", lines, "requests", server.visits, flush=True)
            replacement = phase == 2 and status == 200
            if replacement:
                expected = f"post-replaced {density}"
                wanted = ["/new.png"]
            else:
                expected = f"post-density {phase} {density} 80 40" + f" {density} 1 48 32 48 32" * 2
                wanted = [f"/{kind}{density}.png" for kind in "el"]
            check(lines == [expected.encode()], f"{tag}: unexpected DOM measurements")
            check(ref == (80*density, 40*density), f"{tag}: wrong reference size")
            for path, size in rgb.items():
                check(size == ((48*density, 32*density) if path in wanted else None),
                      f"{tag}: unexpected painted size for {path}")
            return pos, wanted

        time.sleep(1)
        if old == 2:
            guest.enter("/System/bin/menuprobe")
            time.sleep(2)
            guest.key("3")
            time.sleep(2)
            guest.key("alt-f4")
            time.sleep(1)
        guest.enter("touch /System/surf-console")
        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
        # A fresh guest may still be unpacking Android. Wait for the page itself.
        wanted = {"/e%d.png" % old, "/l%d.png" % old}
        deadline = time.monotonic() + 60
        while True:
            im = frame("loading")
            if rectangle(im, REFERENCE) and all(rectangle(im, COLORS[path]) for path in wanted):
                break
            check(time.monotonic() < deadline, "Surf did not show the first page within a minute")
            time.sleep(1)
        (x, y), initial = inspect("start", old, 1)
        initial_log = guest.log.read_bytes()
        check(b"image queue summary: total=2 immediate=1 deferred=1 " in initial_log,
              "Expected an immediate and a deferred candidate")
        check(server.visits[0] == "/first" and sorted(server.visits[1:]) == initial,
              "Unexpected initial requests")
        # Leave the helper command ready in the terminal before starting the HTTP timeout.
        guest.key("alt-tab")
        time.sleep(1)
        guest.text("/System/bin/menuprobe")
        guest.key("alt-tab")
        time.sleep(1)
        mouse((x+140*old, y), "left-down", "left-up", (800, 435))
        try:
            check(server.started.wait(5), "Form not submitted")
            guest.key("alt-tab")
            time.sleep(.65)
            guest.key("ret")
            time.sleep(1.7)
            guest.key("3" if new == 2 else "1")
            time.sleep(1.5)
            guest.key("alt-f4")
            time.sleep(.65)
            guest.key("alt-tab")
            time.sleep(.75)
            held = frame("held")
            observed = rectangle(held, REFERENCE)
            print("held", time.monotonic()-server.start, observed, server.visits, flush=True)
            check(observed == (80*new, 40*new), "Scale not applied during POST")
        finally:
            server.release.set()
        check(not server.expired, "POST timed out")
        time.sleep(4)
        log = guest.log.read_bytes()
        check_return_log(log, (200, status))
        check(log.count(b"reason=retained_response phase=interactive loading=false ") == (status != 200),
              "Wrong retained document phase")
        check(server.visits[3:4] == [("POST", "/submit", b"sample=one")], "Unexpected form")
        _, final = inspect("after", new, 2)
    log = guest.log.read_bytes()
    completed = re.findall(rb"image done: tab=0 src=(/[el][12]\.png|/new\.png) bytes=\d+ priority=\w+ gen=(\d+)", log)
    expected = [(path.encode(), b"1") for path in initial] + [(path.encode(), b"2") for path in final]
    print("image completions", completed, flush=True)
    check(sorted(completed) == sorted(expected), "Unexpected candidate or generation")
    check(sorted(server.visits[4:]) == final, "Missing, duplicate or stale requests")
    print("PASS", args.case, flush=True)


def main():
    cli = parser()
    cli.add_argument("--case", required=True, choices=CASES)
    cli.add_argument("--surf", type=Path, required=True)
    cli.add_argument("--menuprobe", type=Path, default=ROOT / "build/printnative/menuprobe")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = (args.image or ROOT.parent / "anyos/build/common-base/clean" / DISK).resolve(strict=True)
    check(image.name == DISK, "Expected common base")
    print(json.loads((image.parent / "manifest.json").read_text())["commit"], flush=True)
    disk = args.output / "guest.qcow2"
    overlay(image.parent, disk, [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
                                 (args.menuprobe.resolve(strict=True), "/System/bin/menuprobe")])
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server, disk)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
