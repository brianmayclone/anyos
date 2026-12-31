#!/usr/bin/env python3
"""A targeted form submission must respect frame changes and leave the parent usable."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

from PIL import Image

from guest_download_open import Desktop, capture, check, pointer
from common_base import DISK, overlay
import linux_gui


class Site(BaseHTTPRequestHandler):
    def reply(self, body, attachment=False):
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream" if attachment else "text/html")
        if attachment:
            self.send_header("Content-Disposition", 'attachment; filename="late.bin"')
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/favicon.ico":
            return self.send_error(404)
        self.server.visits.append(self.path)
        if self.path == "/":
            controls = b"""<button id="reset" style="width:300px;height:90px">Clear frame</button>
            <script>
            document.getElementById("reset").onclick = function() {
                var child = document.getElementById("child");
                child.addEventListener("load", function() {
                    if (child.src === "about:blank") fetch("/blank");
                }, {once:true});
                child.src = "about:blank";
            };
            </script>""" if self.server.stale else b""
            visible = self.server.stale or self.server.get_form
            frame = b'width="280" height="130"' if visible else b'style="display:none"'
            action = b'action="/submit?old=1" method="get"' if self.server.get_form else b'action="/submit" method="post"'
            self.reply(b"""<!doctype html><title>Parent</title>
            <style>body{margin:0} a{display:block;height:260px;background:#ddebfa}</style>""" + controls + b"""
            <a href="/done">Continue in parent</a>
            <iframe id="child" name="receipt" """ + frame + b"""></iframe>
            <form id="order" """ + action + b""" target="receipt">
              <input type="hidden" name="sample" value="one">
            </form>
            <script>setTimeout(function(){document.getElementById('order').submit()}, 400)</script>""")
        elif self.path == "/submit?sample=one" and self.server.get_form:
            self.server.submitted.set()
            self.reply(b'<body style="background:#e312a9">Receipt</body>')
        elif self.path == "/blank" and self.server.stale:
            self.reply(b"OK")
            self.server.blank.set()
        elif self.path == "/done":
            self.reply(b'<body style="background:#24735c">Done</body>')
        else:
            self.send_error(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.visits.append(("POST", self.path, body))
        self.server.submitted.set()
        if self.server.stale:
            if not self.server.release.wait(35):
                return
            self.reply(b'<body style="background:#e312a9">Late response</body>', self.server.attachment)
        else:
            self.reply(b"" if self.server.empty else b"<title>Receipt</title><body>Frame only</body>")


def exercise(args, disk, server):
    qmp = str(args.output / "qmp")
    args.netdev = f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:10.0.2.100:8795-cmd:nc -N 127.0.0.1 {server.server_port}"
    with linux_gui.boot(args, disk, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        mouse((513, 719), "left-down", "left-up")
        time.sleep(2)
        guest.key("ctrl-l")
        guest.enter("http://10.0.2.100:8795/")
        guest.wait(rb"nav done: tab=0 status=200", 30)
        check(server.submitted.wait(20), f"Missing form submission {server.visits}")
        if server.stale:
            mouse((190, 165), "left-down", "left-up")
            check(server.blank.wait(20), "Missing about:blank load event")
            capture(guest, "before-release")
            server.release.set()
            marker = b"FrameFile" if server.attachment else b"IframeSnapshotDone"
            guest.wait(b"received " + marker + b": tab=0", 25)
        time.sleep(3)
        capture(guest, "after-get" if server.get_form else "after-post")
        mouse((380, 335), "left-down", "left-up")
        time.sleep(3)
        capture(guest, "after-link")
    log = guest.log.read_bytes()
    pages = re.findall(rb"nav done: tab=0 status=200 bytes=(\d+) gen=(\d+)", log)
    frames = log.count(b"received IframeSnapshotDone: tab=0")
    completed = log.count(b"completed frame navigation tab=0")
    print("Requests", server.visits, "pages", pages, "frame responses", frames, "attached", completed)
    expected = ["/", "/submit?sample=one" if server.get_form else ("POST", "/submit", b"sample=one")]
    if server.get_form:
        with Image.open(args.output / "after-get.png") as image:
            rgb = image.convert("RGB")
            check(rgb.getpixel((190, 450)) == (227, 18, 169), "Missing frame response")
            check(rgb.getpixel((380, 335)) == (221, 235, 250), "Missing parent link")
        with Image.open(args.output / "after-link.png") as image:
            check(image.convert("RGB").getpixel((450, 300)) == (36, 115, 92), "Missing destination")
    if server.stale:
        expected.append("/blank")
        with Image.open(args.output / "after-post.png") as image:
            area = image.convert("RGB").crop((50, 370, 454, 620))
            count = dict((rgb, n) for n, rgb in area.getcolors(area.width * area.height)).get((227, 18, 169), 0)
        print("Late frame pixels", count)
        check(count == 0, "Late frame replaced about:blank")
        check(not re.search(rb"download \d+ starts", log), "Stale attachment started a download")
    check(server.visits == expected + ["/done"],
          "Expected one targeted submission followed by the parent link")
    check(log.count(b"received FrameFile: tab=0") == int(server.attachment),
          "Unexpected number of frame files")
    check(len(pages) == 2, "Unexpected top-level navigation")
    check(frames == 1 and completed == int(not server.stale), "Unexpected frame completion")


def main():
    cli = linux_gui.parser()
    cli.add_argument("--surf", type=Path, help="override only the Surf executable")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--get", action="store_true", help="Replace the query and show the result in a visible frame")
    mode.add_argument("--empty", action="store_true", help="Respond with HTTP 200 and zero bytes")
    mode.add_argument("--stale", action="store_true", help="Clear the frame before the POST response")
    mode.add_argument("--stale-file", action="store_true", help="Clear the frame before an attachment")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected a shared base")
    files = [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf")] if args.surf else []
    linux_gui.Guest = Desktop
    with TemporaryDirectory(dir=args.output) as work, ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
        disk = Path(work) / "guest.qcow2"
        overlay(image.parent, disk, files)
        server.get_form = args.get
        server.empty = args.empty
        server.stale = args.stale or args.stale_file
        server.attachment = args.stale_file
        server.blank = Event()
        server.release = Event()
        server.visits = []
        server.submitted = Event()
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            exercise(args, disk, server)
        finally:
            server.release.set()
            server.shutdown()
            thread.join()
    print("PASS named frame", "GET" if args.get else "POST", "and parent navigation")


if __name__ == "__main__":
    main()
