#!/usr/bin/env python3
"""Exercise delayed HTTP headers, independent fetches and Stop in a clean VM."""
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import threading
import time

from PIL import Image

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer

DELAY = 25
FORM = b"""<!doctype html><title>Delayed page</title><body style="background:#315c98">
<form method="post" action="/submit"><input type="hidden" name="sample" value="one">
<button type="submit" style="width:220px;height:80px">Submit once</button></form>"""
POSTED = b"""<!doctype html><title>Posted</title><body style="background:#623b81">
<a href="/stop" style="display:block;width:220px;height:80px">Next</a>
<button id="run" style="width:220px;height:80px">Fetch</button>
<script>
document.getElementById('run').onclick = () => {
    fetch('/slow').then(r => r.text()).then(text => {
        if (text === 'slow') document.body.style.backgroundColor = '#24735c';
    });
    setTimeout(() => {
        fetch('/fast').then(r => r.text()).then(text => {
            if (text === 'fast') document.body.style.backgroundColor = '#b87432';
        });
    }, 800);
};
</script>"""
DONE = b'<!doctype html><title>Retried</title><body style="background:#116796">Done'


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def record(self, data=b""):
        self.server.visits.append((self.command, self.path, data))
        self.server.times.setdefault(self.path, time.monotonic())
        print(self.command, self.path, round(time.monotonic() - self.server.start, 2), flush=True)

    def reply(self, body, mime="text/html"):
        try:
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            print("peer left", self.path, flush=True)

    def do_POST(self):
        self.record(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        if self.path != "/submit":
            return self.send_error(404)
        time.sleep(DELAY)
        self.reply(POSTED)

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        self.record()
        if self.path == "/first":
            time.sleep(DELAY)
            self.reply(FORM)
        elif self.path == "/slow":
            time.sleep(DELAY)
            self.server.slow_sent.set()
            self.reply(b"slow", "text/plain")
        elif self.path == "/fast":
            self.reply(b"fast", "text/plain")
        elif self.path == "/stop":
            # Never answer. Confirm a real socket close before the test
            # navigates away or tears down the guest.
            self.connection.settimeout(15)
            try:
                if self.connection.recv(1):
                    return
            except ConnectionResetError:
                pass
            except TimeoutError:
                return
            self.server.closed.set()
        elif self.path == "/dead":
            # Control for #771. Drop the first connection immediately.
            if self.server.visits.count(("GET", "/dead", b"")) == 2:
                self.reply(DONE)
        else:
            self.send_error(404)


def exercise(args, server):
    qmp = str(args.output / "qmp")
    origin = f"http://10.0.2.2:{server.server_port}"
    server.closed = threading.Event()
    server.slow_sent = threading.Event()
    server.times = {}
    server.start = time.monotonic()
    with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def seen(path):
            limit = time.monotonic() + 15
            while path not in server.times:
                check(time.monotonic() < limit, f"Missing {path}, visits {server.visits}")
                time.sleep(.1)
            return server.times[path]

        def painted(tag, color, deadline):
            while True:
                capture(guest, tag)
                with Image.open(args.output / (tag + ".png")) as im:
                    pixel = im.convert("RGB").getpixel((440, 350))
                if pixel == tuple(bytes.fromhex(color)):
                    print(tag, pixel, round(time.monotonic() - server.start, 2), flush=True)
                    return
                check(time.monotonic() < deadline, f"{tag} got {pixel}, visits {server.visits}")
                time.sleep(.4)

        def delayed(tag, path, color):
            start = seen(path)
            time.sleep(max(0, start + DELAY - time.monotonic()))
            painted(tag, color, start + DELAY + 10)

        guest.enter("/Applications/Surf.app " + origin + "/first")
        delayed("form", "/first", "315c98")
        mouse((160, 173), "left-down", "left-up")
        delayed("posted", "/submit", "623b81")
        mouse((160, 260), "left-down", "left-up")
        start = seen("/slow")
        painted("parallel", "b87432", start + 10)
        check(seen("/fast") > start and not server.slow_sent.is_set(), "No overlapping script requests")
        delayed("script", "/slow", "24735c")
        mouse((160, 173), "left-down", "left-up")
        seen("/stop")
        time.sleep(.6)
        capture(guest, "waiting")
        check(not server.closed.is_set(), "Request already closed before Stop")
        mouse((158, 73))
        clicked = time.monotonic()
        mouse("left-down", "left-up")
        check(server.closed.wait(3), "Stop did not close the pending request")
        print("Stop to disconnect", round(time.monotonic() - clicked, 2), flush=True)
        capture(guest, "stopped")
        mouse((410, 73), "left-down", "left-up")
        guest.key("ctrl-a")
        guest.enter(origin + "/dead")
        painted("retried", "116796", seen("/dead") + 5)
        time.sleep(1)
    expected = [("GET", path, b"") for path in ("/first", "/slow", "/fast", "/stop", "/dead", "/dead")]
    expected.append(("POST", "/submit", b"sample=one"))
    check(Counter(server.visits) == Counter(expected), f"Unexpected requests {server.visits}")
    print("PASS delayed page, single POST, parallel fetch, Stop and one immediate disconnect retry")


if __name__ == "__main__":
    run_fixture(Site, exercise, ThreadingHTTPServer)
