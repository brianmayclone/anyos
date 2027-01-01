#!/usr/bin/env python3
"""Compare Arabic shaping against explicit presentation forms in Surf."""
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import time

from PIL import Image, ImageChops

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from guest_writing_systems import fonts, marker
from linux_gui import parser

# Both columns are logical strings. Bidi display reverses the presentation
# forms, while the font shaper must receive ordinary Arabic in source order.
CASES = (
    ("three-behs", "ببب", "\ufe91\ufe92\ufe90"),
    ("lam-alef", "لا", "\ufefb"),
    ("salaam", "سلام", "\ufeb3\ufefc\ufee1"),
    ("joined", "بب", "\ufe91\ufe90"),
    ("zwnj", "ب\u200cب", "\ufe8f\ufe8f"),
)
COLUMNS = (48, 336)
HEIGHT = 64


def page():
    parts = ['''<!doctype html><meta charset="utf-8"><title>Arabic joining</title>
<style>
body{margin:0;background:white;color:black}
#mark{width:720px;height:8px;background:#136f8f}
.word{position:absolute;width:192px;height:64px;line-height:64px;font-size:32px;text-align:left;white-space:nowrap}
</style><div id="mark"></div>''']
    for i, (_, word, forms) in enumerate(CASES):
        for x, text in zip(COLUMNS, (word, forms)):
            parts.append(f'<div class="word" dir="rtl" style="left:{x}px;top:{32 + i * HEIGHT}px">{text}</div>')
    return "".join(parts).encode("utf-8")


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != "/first":
            return self.send_error(404)
        self.server.visits.append(self.path)
        body = page()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def inspect(frame, box):
    left, top, right, bottom = box
    check((right - left, bottom - top) == (720, 8), f"Unexpected reference bar {box}")
    failures, references = [], set()
    for i, (name, _, _) in enumerate(CASES):
        y = top + 32 + i * HEIGHT
        actual, expected = (frame.crop((left + x, y, left + x + 192, y + HEIGHT)) for x in COLUMNS)
        ink = ImageChops.invert(expected).getbbox()
        diff = ImageChops.difference(actual, expected).getbbox()
        print(name, "reference ink", ink, "pixel difference bounds", diff, flush=True)
        if not ink or diff or expected.tobytes() in references:
            failures.append(name)
        references.add(expected.tobytes())
    check(not failures, f"Missing, identical or mismatched Arabic glyphs: {failures}")


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, cpus=3, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        mouse((810, 475))
        deadline = time.monotonic() + 20
        while True:
            time.sleep(.5)
            capture(guest, "arabic")
            with Image.open(args.output / "arabic.png") as screen:
                frame = screen.convert("RGB")
            box = marker(frame)
            if box:
                break
            check(time.monotonic() < deadline, f"Missing page marker, visits {server.visits}")
    check(server.visits == ["/first"], f"Unexpected visits {server.visits}")
    inspect(frame, box)
    print("PASS Arabic joining, lam-alef ligature and ZWNJ match presentation forms")


if __name__ == "__main__":
    cli = parser()
    for name in ("--font-lib", "--font"):
        cli.add_argument(name, type=Path)
    run_fixture(Site, exercise, cli=cli, extra_files=fonts)
