#!/usr/bin/env python3
"""Exercise Ctrl+L while a local page moves DOM focus during address entry."""
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from PIL import Image

from guest_navigation import boot, capture, check, pointer
from linux_gui import parser

ORIGIN = "http://10.0.2.100"
PAGE = """<!doctype html><title>Focus check</title>
<style>body{background:#356282}input{display:block;width:480px;height:60px}</style>
<form action="/search"><input id="first" name="first"><input id="second" name="second"></form>
<script>
var first=document.getElementById('first'), second=document.getElementById('second');
first.addEventListener('input',function(){
    if (first.value !== 'a') return;
    document.body.style.backgroundColor = '#7b5794';
    %s
});
second.addEventListener('input',function(){document.body.style.backgroundColor='#b83535';});
</script>"""
DELAY = """setTimeout(function(){
    second.focus();
    if (document.activeElement===second) document.body.style.backgroundColor='#24735c';
},1800);"""


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        self.server.visits.append(self.path)
        print(self.path, flush=True)
        body = (PAGE % (DELAY if self.path == "/delayed" else "")).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, disk, server):
    # Keep external suggestions and searches off the network even on failure.
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, qmp=qmp, cpus=3) as guest, pointer(guest, qmp) as mouse:
        def snapshot(name):
            capture(guest, name)
            with Image.open(args.output / f"{name}.png") as image:
                color = bytes(image.convert("RGB").getpixel((650, 310))).hex()
            print(name, color, flush=True)
            return color

        guest.open_terminal()
        time.sleep(1)
        guest.enter("/Applications/Surf.app " + ORIGIN + "/first")
        guest.wait(b"nav done: tab=0 status=200", 20)
        time.sleep(2)
        snapshot("start")
        colors = []
        for stage, target in [("plain", "/delayed"), ("timed", "/releases/latest"),
                              ("clicked", "/final")]:
            if stage == "clicked":
                mouse((396, 74), "left-down", "left-up")
                guest.key("ctrl-a")
            else:
                mouse((205, 160), "left-down", "left-up")
                guest.key("a")
                time.sleep(.3)
                colors.append(snapshot(stage + "-field"))
                guest.key("ctrl-l")
            time.sleep(.4)
            guest.text(ORIGIN)
            colors.append(snapshot(stage + "-prefix"))
            guest.text(target)
            time.sleep(.4)
            colors.append(snapshot(stage))
            guest.key("ret")
            time.sleep(2)
            snapshot(stage + "-after")

    check(server.visits == ["/first", "/delayed", "/releases/latest", "/final"],
          "Unexpected address or search submission")
    check(colors == ["7b5794"] * 4 + ["24735c"] * 2 + ["356282"] * 2,
          f"Check page input and delayed focus markers: {colors}")


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
        server.visits = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, args.image, server)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
