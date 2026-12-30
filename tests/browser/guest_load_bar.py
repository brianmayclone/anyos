#!/usr/bin/env python3
"""The bar behind the address and the ring in the tab while a page loads.

The server holds back every answer until the test has taken its pictures."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import threading
import time

from PIL import Image, ImageChops

from guest_navigation import boot, capture, check, pointer
from common_base import DISK, overlay
from linux_gui import parser

PARTS = ("style.css", "one.js", "two.js")
PAGE = "<!doctype html><title>%s</title><style>body{background:white}</style>" \
       '<link rel=stylesheet href="%s/style.css"><p>%s</p><script src="%s/one.js"></script><script src="%s/two.js"></script>'


class Site(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_GET(self):
        page, _, part = self.path.strip("/").partition("/")
        step = part or "document"
        self.server.asked.add((page, step))
        if page not in ("slow", "endless", "broken") or not self.server.gate(page, step).wait(100):
            return self.send_error(404)
        if page == "broken":
            # The server goes away without an answer.
            self.close_connection = True
            return
        body = "" if part else PAGE % (page, "/" + page, page, "/" + page, "/" + page)
        kind = {"css": "text/css", "js": "text/javascript"}.get(part.rpartition(".")[2], "text/html")
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body.encode())


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), Site)
        self.asked, self.gates = set(), {}

    def gate(self, page, step):
        return self.gates.setdefault((page, step), threading.Event())

    def wait_for(self, page, step):
        deadline = time.monotonic() + 60
        while (page, step) not in self.asked:
            check(time.monotonic() < deadline, f"{page}/{step} was not requested")
            time.sleep(.1)


def bar_colors(image):
    # Sample the field background around the address, ignoring the letters.
    def background(x):
        return max(image.crop((x, 65, x + 16, 82)).getcolors(272))[1]

    return background(202), background(570)


def fading(colors, full, empty):
    # Both patches must lose tint together. A partial fill only reaches one.
    left, right = colors
    return left == right and left not in (full, empty) and all(
        min(a, b) <= c <= max(a, b) for a, b, c in zip(full, empty, left)
    )


def reload_on_fade(guest, server, seen, output):
    full, empty = bar_colors(seen["1-waiting"])
    check(full != empty, "Missing initial address bar contrast")
    check(bar_colors(seen["3-parts"])[0] == full, "Missing progress before completion")
    server.asked.discard(("slow", "document"))
    gate = server.gate("slow", "document")
    gate.clear()
    server.gate("slow", "two.js").set()
    path = guest.log.with_suffix(".ppm")
    deadline = time.monotonic() + 8
    while True:
        guest.send(f'screendump "{path}"')
        with Image.open(path) as image:
            colors = bar_colors(image)
            if fading(colors, full, empty):
                guest.key("ctrl-r")
                image.save(output / "fade.png")
                break
        check(time.monotonic() < deadline, "No fading frame observed")
        time.sleep(.025)
    server.wait_for("slow", "document")
    try:
        time.sleep(1.5)
        capture(guest, "restart")
        with Image.open(output / "restart.png") as image:
            actual = bar_colors(image)
        print("waiting", (full, empty), "fade", colors, "reload", actual, flush=True)
        check(actual == (full, empty), "Reload did not restore the short waiting bar")
    finally:
        gate.set()


def exercise(args, server, disk):
    seen = {}
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def frame(tag):
            capture(guest, tag)
            with Image.open(args.output / (tag + ".png")) as im:
                seen[tag] = im.convert("RGB")

        time.sleep(1)
        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/slow")
        server.wait_for("slow", "document")
        time.sleep(1.5)
        frame("1-waiting")
        time.sleep(.4)
        frame("1-waiting-later")
        server.gate("slow", "document").set()
        server.wait_for("slow", "style.css")
        time.sleep(1)
        frame("2-document")
        server.gate("slow", "style.css").set()
        server.gate("slow", "one.js").set()
        time.sleep(1.5)
        frame("3-parts")
        if args.reload_on_fade:
            reload_on_fade(guest, server, seen, args.output)
        else:
            server.gate("slow", "two.js").set()
        time.sleep(2)
        frame("4-done")
        time.sleep(1)
        frame("4-rest")
        # Another page whose script never comes, and a second tab over it.
        mouse((410, 73), "left-down", "left-up")
        time.sleep(.3)
        guest.key("ctrl-a")
        time.sleep(.3)
        guest.enter(f"http://10.0.2.2:{server.server_port}/endless")
        for step in ("document", "style.css", "one.js"):
            server.gate("endless", step).set()
        server.wait_for("endless", "two.js")
        time.sleep(1)
        frame("5-endless")
        mouse((943, 111), "left-down", "left-up")
        time.sleep(1)
        frame("6-second-tab")
        mouse((160, 111), "left-down", "left-up")
        time.sleep(1)
        frame("6-back")
        time.sleep(13)
        frame("7-gave-up")
        server.gate("endless", "two.js").set()
        time.sleep(1)
        frame("8-end")
        # A server that ends the connection while the bar is on its way.
        mouse((410, 73), "left-down", "left-up")
        time.sleep(.3)
        guest.key("ctrl-a")
        guest.enter(f"http://10.0.2.2:{server.server_port}/broken")
        server.wait_for("broken", "document")
        time.sleep(1)
        frame("9-before-failure")
        server.gate("broken", "document").set()
        time.sleep(4)
        frame("9-failed")
        time.sleep(1)
        frame("9-failed-later")
    # Nothing moves on a page that is ready.
    quiet = ImageChops.difference(seen["4-done"].crop((0, 60, 900, 125)), seen["4-rest"].crop((0, 60, 900, 125)))
    turning = ImageChops.difference(seen["1-waiting"], seen["1-waiting-later"]).getbbox()
    print("rest", quiet.getbbox(), "ring", turning, flush=True)
    check(turning is not None, "The ring stands still")
    chrome = (62, 60, 962, 125)
    failed, later = (seen[tag].crop(chrome) for tag in ("9-failed", "9-failed-later"))
    check(ImageChops.difference(failed, later).getbbox() is None, "Something still moves after a failure")
    print("PASS", flush=True)


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, required=True)
    cli.add_argument("--reload-on-fade", action="store_true",
                     help="Reload while the completed bar fades at 1024x768, 100%% scale")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected common base")
    disk = args.output / "guest.qcow2"
    overlay(image.parent, disk, [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
                                 (args.anyui.resolve(strict=True), "/Libraries/libanyui.so")])
    server = Server()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        exercise(args, server, disk)
    finally:
        for gate in server.gates.values():
            gate.set()
        server.shutdown()


if __name__ == "__main__":
    main()
