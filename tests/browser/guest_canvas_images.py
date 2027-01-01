#!/usr/bin/env python3
"""Pictures on a canvas, and locks shared by a page and its frame, in anyOS.

Locks need a secure context, so their page comes from the web server of anyOS."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
from pathlib import Path
import re
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check
from common_base import DISK, overlay
from density_probe import rectangle
from linux_gui import parser

RED, BLUE, GREEN = (209, 69, 23), (17, 91, 183), (24, 153, 85)
PAGE = """<!doctype html><meta charset="utf-8"><title>Canvas pictures</title>
<style>body{margin:12px;background:white} img{display:none} canvas{display:block;margin-bottom:12px}</style>
<canvas id="a" width="120" height="60"></canvas><canvas id="b" width="120" height="60"></canvas>
<img id="own" src="/own.png"><img id="moved" src="/moved.png"><img id="other" src="@OTHER@/green.png">
<script>
const attempt = f => { try { f(); return "ok"; } catch (e) { return e.name; } };
const get = id => document.getElementById(id);
const ready = setInterval(() => {
    if (![...document.images].every(image => image.complete)) return;
    clearInterval(ready);
    const a = get("a").getContext("2d"), b = get("b").getContext("2d");
    a.drawImage(get("own"), 0, 0, 120, 60);
    const read = attempt(() => a.getImageData(0, 0, 1, 1));
    const pixel = [...a.getImageData(10, 10, 1, 1).data].join();
    b.drawImage(get("other"), 0, 0, 120, 60);
    const c = document.createElement("canvas").getContext("2d");
    c.drawImage(get("moved"), 0, 0);
    console.log("canvas-own " + read + " " + pixel + " " + attempt(() => a.canvas.toDataURL()));
    console.log("canvas-other " + attempt(() => b.getImageData(0, 0, 1, 1)) + " " + attempt(() => b.canvas.toDataURL()));
    console.log("canvas-moved " + attempt(() => c.getImageData(0, 0, 1, 1)));
}, 50);
// Go on as soon as the test has its picture of this page.
setInterval(async () => { if ((await fetch("/next")).status === 200) location = "http://localhost/"; }, 1000);
</script>"""
LOCKS = """<!doctype html><title>Locks</title><body><script>
if (location.hash === "#frame") {
    navigator.locks.request("shared", async () => {
        parent.postMessage("held", "*");
        await new Promise(done => setTimeout(done, 1500));
        parent.postMessage("frame", "*");
        await new Promise(done => setTimeout(done, 200));
    });
} else {
    const order = [];
    addEventListener("message", e => {
        if (e.data !== "held") return order.push(e.data);
        navigator.locks.request("shared", () => { console.log("lock-order " + [...order, "page"].join()); });
    });
    const frame = document.createElement("iframe");
    frame.src = "/#frame";
    document.body.append(frame);
}
</script>"""


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.path == "/moved.png":
            self.send_response(302)
            self.send_header("Location", self.server.other + "/green.png")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if self.path in ("/own.png", "/green.png"):
            im = Image.new("RGB", (40, 20), GREEN)
            if self.path == "/own.png":
                im.paste(RED, (0, 0, 20, 20))
                im.paste(BLUE, (20, 0, 40, 20))
            data = BytesIO()
            im.save(data, "PNG")
            mime, body = "image/png", data.getvalue()
        elif self.path == "/":
            mime, body = "text/html", PAGE.replace("@OTHER@", self.server.other).encode()
        elif self.path == "/next":
            self.send_response(200 if self.server.captured.is_set() else 204)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, address, disk, captured):
    with boot(args, disk, fresh=True, online=True, qmp=str(args.output / "qmp")) as guest:
        def wait(text):
            deadline = time.monotonic() + 60
            while text not in (log := guest.log.read_bytes()):
                check(time.monotonic() < deadline, f"No {text.decode()} within a minute")
                time.sleep(1)
            return log

        time.sleep(1)
        guest.enter("svc start httpd")
        time.sleep(3)
        guest.enter("touch /System/surf-console")
        guest.enter("/Applications/Surf.app " + address)
        wait(b"canvas-moved ")
        time.sleep(1)
        capture(guest, "page")
        captured.set()
        log = wait(b"lock-order ")
    found = dict(re.findall(rb"(canvas-\w+|lock-order) ([^\r\n]+)", log))
    print(found, flush=True)
    check(found == {
        b"canvas-own": b"ok 209,69,23,255 ok",
        b"canvas-other": b"SecurityError SecurityError",
        b"canvas-moved": b"SecurityError",
        b"lock-order": b"frame,page",
    }, "Unexpected results")
    with Image.open(args.output / "page.png") as im:
        im = im.convert("RGB")
        sizes = [rectangle(im, color) for color in (RED, BLUE, GREEN)]
    print("painted", sizes, flush=True)
    check(sizes == [(60, 60), (60, 60), (120, 60)], "Unexpected painted sizes")
    print("PASS", flush=True)


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected common base")
    disk = args.output / "guest.qcow2"
    locks = args.output / "index.html"
    locks.write_text(LOCKS)
    overlay(image.parent, disk, [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
                                 (locks, "/Users/Shared/www/index.html")])
    captured = threading.Event()
    servers = [ThreadingHTTPServer(("127.0.0.1", 0), Site) for _ in range(2)]
    urls = [f"http://10.0.2.2:{server.server_port}" for server in servers]
    for server, other in zip(servers, reversed(urls)):
        server.other, server.captured = other, captured
        threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        exercise(args, urls[0] + "/", disk, captured)
    finally:
        for server in servers:
            server.shutdown()


if __name__ == "__main__":
    main()
