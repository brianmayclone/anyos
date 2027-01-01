#!/usr/bin/env python3
"""Measure the first block against the viewport in quirks and standards mode."""
from http.server import BaseHTTPRequestHandler
import time

from PIL import Image, ImageChops

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer

# The first block is painted in a different colour on each page. The body
# background fills the viewport, including the space above that block.
CASES = [
    ("first", "pre", False, "", 8),
    ("paragraph", "p", False, "", 8),
    ("heading", "h1", False, "", 8),
    ("explicit", "h1", False, "margin-top:21px", 21),
    ("standard", "h1", True, "", 21),
    ("control", "div", False, "margin-top:20px", 20),
]


def colour(i):
    return (35 + i * 27, 86, 108)


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        for i, (name, tag, standard, style, _) in enumerate(CASES):
            if self.path == "/" + name:
                break
        else:
            return self.send_error(404)
        self.server.visits.append(name)
        following = CASES[(i + 1) % len(CASES)][0]
        body = (("<!doctype html>" if standard else "") +
                '<html><body style="background:#eff5fa">' +
                f'<{tag} style="background:#{bytes(colour(i)).hex()};{style}">abc</{tag}>' +
                f'<a style="position:absolute;left:40px;top:120px;width:220px;height:70px;'
                f'background:#cee4ee" href="/{following}">Next</a></body></html>').encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def bounds(frame, rgb):
    diff = ImageChops.difference(frame, Image.new("RGB", frame.size, rgb))
    r, g, b = diff.split()
    return ImageChops.lighter(r, ImageChops.lighter(g, b)).point([255] + [0] * 255).getbbox()


def locate(frame, i):
    # The desktop wallpaper can contain isolated pixels of the same colour.
    page = bounds(frame, (239, 245, 250))
    block = bounds(frame.crop(page), colour(i)) if page else None
    if block and block[2] - block[0] > 600:
        return page, block[:2]
    return None


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    positions = []
    with boot(args, args.image, fresh=True, qmp=qmp, cpus=3) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        for i, (name, *_) in enumerate(CASES):
            deadline = time.monotonic() + 15
            while True:
                time.sleep(.5)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as screen:
                    frame = screen.convert("RGB")
                result = locate(frame, i)
                if result:
                    page, offset = result
                    break
                check(time.monotonic() < deadline, f"Missing {name}, visits {server.visits}")
            print(name, offset, flush=True)
            positions.append(offset)
            if i + 1 < len(CASES):
                mouse((page[0] + 85, page[1] + 135), "left-down", "left-up")
    check(server.visits == [row[0] for row in CASES], "Unexpected navigation")
    check(positions == [(8, row[-1]) for row in CASES], f"Unexpected margins {positions}")
    print("PASS first body margins, explicit CSS and standards controls")


if __name__ == "__main__":
    run_fixture(Site, exercise)
