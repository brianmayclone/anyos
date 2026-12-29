#!/usr/bin/env python3
"""Check Surf's native retry view for HTTP errors without a usable document."""
from http.server import BaseHTTPRequestHandler
import time

from PIL import Image

from guest_callback_history import run_fixture
from return_log import MARKER, RETRY_STATUSES, check_return_log
from guest_navigation import boot, capture, check, pointer

EMPTY = "/signin/empty?sample=" + MARKER
BINARY = "/signin/binary?sample=" + MARKER


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.visits.append(("POST", self.path, data))
        self.send_response(503)
        self.send_header("Content-Length", "0")
        self.end_headers()
        print("form response 503", flush=True)

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        visits = self.server.visits
        visits.append(self.path)
        if self.path == "/first" and visits.count("/first") == 2:
            status, mime, body = 404, "text/html", b""
        elif self.path == EMPTY and visits.count(EMPTY) in (1, 2, 4):
            status, mime, body = 503, "text/plain", b""
        elif self.path == BINARY and visits.count(BINARY) == 1:
            status, mime, body = 502, "application/octet-stream", b"\x00\x01\x02"
        else:
            pages = {
                "/first": ("315c98", EMPTY + "#section"),
                EMPTY: ("000000", BINARY),
                BINARY: ("225599", EMPTY),
            }
            if self.path not in pages:
                self.send_error(404)
                return
            color, target = pages[self.path]
            status, mime = 200, "text/html"
            script = ""
            if self.path == EMPTY:
                script = """<script>
                    if (location.hash === "#section") document.body.style.backgroundColor = "#623b81";
                </script>"""
            content = f'<a href="{target}" style="display:block;width:250px;height:120px">Continue</a>'
            if self.path == "/first" and visits.count("/first") == 3:
                content = """<form method="post" action="/submit">
                    <input type="hidden" name="sample" value="one">
                    <button type="submit" style="width:220px;height:80px">Submit once</button></form>"""
            body = (f'<!doctype html><title>Retry</title><body style="background:#{color}">'
                    f'{content}{script}').encode()
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        print("response", len(visits), status, flush=True)


def exercise(args, server):
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
        for name, point, expected in [
            ("first", None, "315c98"),
            ("empty", (200, 200), None),
            ("dismiss", (86, 73), "315c98"),
            ("empty-again", (200, 200), None),
            ("retry-empty", (158, 73), "623b81"),
            ("reload-empty", (158, 73), None),
            ("retry-fragment", (158, 73), "623b81"),
            ("binary", (200, 200), None),
            ("retry-binary", (155, 394), "225599"),
            ("failed-back", (86, 73), None),
            ("dismiss-back", (86, 73), "225599"),
            ("back", (86, 73), "315c98"),
        ]:
            if point:
                mouse(point, "left-down", "left-up")
            mouse((480, 360))
            deadline = time.monotonic() + 10
            while True:
                time.sleep(.5)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as image:
                    frame = image.convert("RGB")
                if expected:
                    ready = frame.getpixel((440, 350)) == tuple(bytes.fromhex(expected))
                else:
                    # The native error view has a heading and a primary button.
                    text = frame.crop((110, 246, 490, 284)).convert("L").getextrema()
                    ready = text[1] - text[0] > 80 and frame.getpixel((130, 394)) != frame.getpixel((440, 394))
                if ready:
                    print(name, flush=True)
                    break
                check(time.monotonic() < deadline, f"Unexpected page on {name}")
        # A completed POST must leave the form visible, with the same status
        # message as the empty GET but without a GET retry button.
        status = (67, 674, 166, 691)
        with Image.open(args.output / "empty.png") as error:
            expected_status = error.convert("RGB").crop(status).tobytes()
        check(frame.crop(status).tobytes() != expected_status, "Stale error status before POST")
        mouse((160, 173), "left-down", "left-up")
        mouse((480, 360))
        deadline = time.monotonic() + 10
        while True:
            time.sleep(.5)
            capture(guest, "post")
            with Image.open(args.output / "post.png") as image:
                result = image.convert("RGB")
            if result.crop(status).tobytes() == expected_status:
                break
            check(time.monotonic() < deadline, "Missing POST error status")
        check(result.getpixel((440, 350)) == (49, 92, 152), "POST replaced the form with a retry view")
        time.sleep(1)
    expected = ["/first"] + [EMPTY] * 5 + [BINARY] * 2 + ["/first"] * 2
    check(server.visits == expected + [("POST", "/submit", b"sample=one")], "Unexpected retry sequence")
    check_return_log((args.output / "verify.log").read_bytes(), RETRY_STATUSES)
    print("PASS empty and binary HTTP errors, retry, Back and single form POST")


if __name__ == "__main__":
    run_fixture(Fixture, exercise)
