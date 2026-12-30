#!/usr/bin/env python3
"""A script submits to a hidden named frame. The parent link must still work."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

from guest_download_open import Desktop, capture, check, pointer
from common_base import DISK, overlay
import linux_gui


class Site(BaseHTTPRequestHandler):
    def reply(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/favicon.ico":
            return self.send_error(404)
        self.server.visits.append(self.path)
        if self.path == "/":
            self.reply(b"""<!doctype html><title>Parent</title>
            <style>body{margin:0} a{display:block;height:360px;background:#ddebfa}</style>
            <a href="/done">Continue in parent</a>
            <iframe name="receipt" style="display:none"></iframe>
            <form id="order" action="/submit" method="post" target="receipt">
              <input type="hidden" name="sample" value="one">
            </form>
            <script>setTimeout(function(){document.getElementById('order').submit()}, 400)</script>""")
        elif self.path == "/done":
            self.reply(b'<body style="background:#24735c">Done</body>')
        else:
            self.send_error(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.visits.append(("POST", self.path, body))
        self.reply(b"" if self.server.empty else b"<title>Receipt</title><body>Frame only</body>")
        self.server.posted.set()


def exercise(args, disk, server):
    qmp = str(args.output / "qmp")
    args.netdev = f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:10.0.2.100:8795-cmd:nc -N 127.0.0.1 {server.server_port}"
    with linux_gui.boot(args, disk, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        mouse((513, 719), "left-down", "left-up")
        time.sleep(2)
        guest.key("ctrl-l")
        guest.enter("http://10.0.2.100:8795/")
        guest.wait(rb"nav done: tab=0 status=200", 30)
        check(server.posted.wait(20), f"Missing form POST {server.visits}")
        time.sleep(3)
        capture(guest, "after-post")
        mouse((380, 335), "left-down", "left-up")
        time.sleep(3)
        capture(guest, "after-link")
    log = guest.log.read_bytes()
    pages = re.findall(rb"nav done: tab=0 status=200 bytes=(\d+) gen=(\d+)", log)
    frames = log.count(b"received IframeSnapshotDone: tab=0")
    completed = log.count(b"completed frame navigation tab=0")
    print("Requests", server.visits, "pages", pages, "frame responses", frames, "attached", completed)
    check(server.visits == ["/", ("POST", "/submit", b"sample=one"), "/done"],
          "Expected one targeted POST followed by the parent link")
    check(len(pages) == 2, "Unexpected top-level navigation")
    check(frames == completed == 1, "Expected exactly one completed child navigation")


def main():
    cli = linux_gui.parser()
    cli.add_argument("--surf", type=Path, help="override only the Surf executable")
    cli.add_argument("--empty", action="store_true", help="Respond with HTTP 200 and zero bytes")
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
        server.empty = args.empty
        server.visits = []
        server.posted = Event()
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            exercise(args, disk, server)
        finally:
            server.shutdown()
            thread.join()
    print("PASS named frame POST and parent navigation")


if __name__ == "__main__":
    main()
