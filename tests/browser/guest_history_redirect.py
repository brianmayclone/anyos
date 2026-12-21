#!/usr/bin/env python3
"""Exercise Back, Forward and Reload when an earlier page has moved."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        if self.path not in ("/home", "/details", "/moved", "/latest"):
            self.send_error(404)
            return
        visits = self.server.visits
        visits.append(self.path)
        moved = {"/home": "/moved", "/moved": "/latest"}
        if self.path in moved and visits.count(self.path) > 1:
            self.send_response(302)
            self.send_header("Location", moved[self.path])
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        color = {"/home": "5b93ab", "/details": "598277",
                 "/moved": "b97a4e", "/latest": "724ca8"}[self.path]
        body = f"""<!doctype html><title>{self.path}</title>
            <body style="background:#{color}">
            <a href="/details" style="display:block;width:300px;height:120px">Details</a>
            </body>""".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, server):
    disk = args.output / "guest.qcow2"
    files = [(args.surf, "/Applications/Surf.app/Surf")] if args.surf else []
    overlay(args.base, disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, standard_user=True, qmp=qmp) as guest, \
            pointer(guest, qmp) as mouse:
        guest.open_terminal()
        enter(guest, f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/home")
        for name, button, color, states in [
            ("home", None, (91, 147, 171), (False, False)),
            # Click the empty part of the block link, away from the text.
            ("details", (260, 200), (89, 130, 119), (True, False)),
            ("back-redirect", (86, 73), (185, 122, 78), (False, True)),
            ("reload-redirect", (158, 73), (114, 76, 168), (False, True)),
            ("forward", (122, 73), (89, 130, 119), (True, False)),
            ("back", (86, 73), (114, 76, 168), (False, True)),
            ("again", (122, 73), (89, 130, 119), (True, False)),
        ]:
            if button:
                mouse(button, "left-down", "left-up")
            mouse((480, 360))
            # Wait for the loaded document and its toolbar update independently
            # of worker scheduling and the host's current VM load.
            deadline = time.monotonic() + 8
            while True:
                time.sleep(.25)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as image:
                    frame = image.convert("RGB")
                actual = frame.getpixel((340, 300))
                active = tuple(frame.crop((x-10, 63, x+10, 83)).convert("L").getextrema()[1] > 160
                               for x in (86, 122))
                if actual == color and active == states:
                    break
                check(time.monotonic() < deadline,
                      f"{name}: document {actual}, toolbar {active}, expected {color}, {states}")
    check(server.visits == ["/home", "/details", "/home", "/moved", "/moved",
                            "/latest", "/details", "/latest", "/details"], "wrong request order")
    print("PASS redirects replace traversed and reloaded entries without losing Forward")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--base", type=Path, default=ROOT / "current")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with HTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.visits = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server)
        finally:
            server.shutdown()
