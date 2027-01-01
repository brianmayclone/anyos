#!/usr/bin/env python3
"""Check Surf toolbar history around a synthetic return page in a clean VM."""
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, pointer
from common_base import DISK, ROOT, overlay
from linux_gui import parser
from return_log import CALLBACK_STATUSES, MARKER, check_return_log

CALLBACK = "/callback?sample=" + MARKER
SIGN_IN = "/signin/page?sample=" + MARKER
BUSY = "/signin/busy?sample=" + MARKER
PAGES = {
    "/first": ("315c98", "/redirect"),
    CALLBACK: ("b87432", "/last"),
    "/last": ("24735c", SIGN_IN + "#section"),
    SIGN_IN: ("623b81", BUSY),
    BUSY: ("225599", None),
}


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        self.server.visits.append(self.path)
        if self.path == "/redirect":
            self.send_response(302)
            self.send_header("Location", CALLBACK)
            body = b""
        elif self.path == BUSY and self.server.visits.count(BUSY) == 1:
            self.send_response(503)
            self.send_header("Content-Type", "Text/Plain; charset=utf-8")
            body = b"Temporarily unavailable. <b>Try again.</b>"
        elif self.path in PAGES:
            color, target = PAGES[self.path]
            link = f'<a href="{target}" style="display:block;width:250px;height:120px">Continue</a>' if target else ""
            if self.path == SIGN_IN and self.server.visits.count(SIGN_IN) == 2:
                # The document sees the fragment. The server sees only path and query.
                link += """<script>
                    if (location.hash === "#section") document.body.style.backgroundColor = "#665522";
                </script>"""
            body = f'<!doctype html><title>History</title><body style="background:#{color}">{link}</body>'.encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
        else:
            self.send_error(404)
            return
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, server):
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
        for name, point, path in [
            ("first", None, "/first"),
            ("return", (200, 200), CALLBACK),
            ("leave-return", (86, 73), "/first"),
            ("return-again", (200, 200), CALLBACK),
            ("last", (200, 200), "/last"),
            ("back", (86, 73), "/first"),
            ("forward", (122, 73), "/last"),
            ("sign-in", (200, 200), SIGN_IN),
            ("reload", (158, 73), SIGN_IN),
            ("busy", (200, 200), BUSY),
            ("retry", (158, 73), BUSY),
            ("leave-sign-in", (86, 73), "/last"),
        ]:
            if point:
                mouse(point, "left-down", "left-up")
            mouse((480, 360))
            expected = tuple(bytes.fromhex(PAGES[path][0]))
            if name == "reload":
                expected = (102, 85, 34)
            if name == "busy":
                expected = (255, 255, 255)
            deadline = time.monotonic() + 15
            while True:
                time.sleep(.4)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as image:
                    frame = image.convert("RGB")
                    pixel = frame.getpixel((340, 300))
                    # An empty white canvas is not an error document.
                    visible = name != "busy" or frame.crop((68, 128, 450, 200)).convert("L").getextrema()[0] < 128
                if pixel == expected and visible:
                    print(name, pixel, flush=True)
                    break
                check(time.monotonic() < deadline, f"{name}: got {pixel}, expected {expected}")
    check(server.visits == ["/first", "/redirect", CALLBACK, "/first", "/redirect", CALLBACK,
                            "/last", "/first", "/last", SIGN_IN, SIGN_IN, BUSY, BUSY, "/last"],
          "Unexpected request sequence during callback traversal")
    check_return_log((args.output / "verify.log").read_bytes(), CALLBACK_STATUSES)
    print("PASS Back and Forward skipped the callback, Reload kept both targets and serial omitted the marker")


def run_fixture(handler, exercise, server_type=HTTPServer, *, cli=None, extra_files=None):
    if cli is None:
        cli = parser()
    cli.add_argument("--surf", type=Path, help="replacement Surf executable for the private overlay")
    cli.add_argument("--ui", type=Path, help="libanyui.so matching the replacement Surf ABI")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    args.image = (args.image or ROOT / "clean" / DISK).resolve(strict=True)
    print(json.loads((args.image.parent / "manifest.json").read_text())["commit"], flush=True)
    extra = extra_files(args) if extra_files else []
    if args.surf or args.ui or extra:
        check(args.image.name == DISK, "Expected a published base image")
        disk = args.output / "guest.qcow2"
        files = [(path.resolve(strict=True), dest) for path, dest in (
            (args.surf, "/Applications/Surf.app/Surf"), (args.ui, "/Libraries/libanyui.so")
        ) if path]
        overlay(args.image.parent, disk, files + extra)
        args.image = disk
    with server_type(("127.0.0.1", 0), handler) as server:
        server.visits = []
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server)
        finally:
            server.shutdown()


if __name__ == "__main__":
    run_fixture(Fixture, exercise)
