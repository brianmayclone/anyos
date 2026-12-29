#!/usr/bin/env python3
"""Check Forward after Back failed while the visible page had same-URL states."""
from http.server import BaseHTTPRequestHandler
import time

from PIL import Image

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        visits = self.server.visits
        visits.append(self.path)
        if self.path == "/first" and visits.count("/first") == 1:
            status = 200
            body = b"""<!doctype html><body style="background:#315c98">
                <a href="/page" style="display:block;width:250px;height:120px">Continue</a>"""
        elif self.path == "/page":
            status = 200
            body = b"""<!doctype html><title>Two states</title><body style="background:#000000">
                <a href="/missing" style="display:block;width:250px;height:120px">Unavailable</a>
                <script>
                const original = document.body;
                history.replaceState({color:"#24735c"}, "");
                history.pushState({color:"#623b81"}, "");
                original.style.backgroundColor = "#b87432";
                window.addEventListener("popstate", e => {
                    console.log("history-probe-popstate");
                    if (document.body === original && e.state === history.state)
                        original.style.backgroundColor = e.state.color;
                });
                </script>"""
        else:
            status, body = 503, b""
        self.send_response(status)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)
        print("response", len(visits), status, flush=True)


def exercise(args, server):
    def event_count():
        return (args.output / "verify.log").read_bytes().count(b"history-probe-popstate")

    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("touch /System/surf-console")
        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
        back, forward = (86, 73), (122, 73)
        for name, point, color, arrows, events in [
            ("first", None, "315c98", (False, False), 0),
            ("second-state", (200, 200), "b87432", (True, False), 0),
            ("first-state", back, "24735c", (True, True), 1),
            ("failed-back", back, None, (True, True), 1),
            ("resume", forward, "24735c", (True, True), 1),
            ("next-state", forward, "623b81", (True, False), 2),
            ("previous-state", back, "24735c", (True, True), 3),
            ("failed-link", (200, 200), None, (True, True), 3),
            ("forward-after-link", forward, "623b81", (True, False), 4),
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
                active = tuple(frame.crop((x-10, 63, x+10, 83)).convert("L").getextrema()[1] > 160
                               for x in (86, 122))
                if color:
                    ready = frame.getpixel((440, 350)) == tuple(bytes.fromhex(color))
                else:
                    ready = frame.getpixel((130, 394)) != frame.getpixel((440, 394))
                if ready and active == arrows:
                    observed = event_count()
                    check(observed == events, f"{name}: got {observed} popstate events, expected {events}")
                    print(name, active, "popstate", observed, flush=True)
                    break
                check(time.monotonic() < deadline, f"Unexpected page on {name}, arrows {active}")
    check(event_count() == 4, "Expected exactly four popstate events in the complete guest log")
    check(server.visits == ["/first", "/page", "/first", "/missing"], "Unexpected reload during traversal")
    print("PASS Forward restored the original state before the next popstate")


if __name__ == "__main__":
    run_fixture(Fixture, exercise)
