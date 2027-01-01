#!/usr/bin/env python3
"""Check that a failed form submission leaves navigation in the old page usable."""
from http.server import BaseHTTPRequestHandler
import re
import time

from PIL import Image

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from return_log import check_form_log, PREFIX


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, mime, body):
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        data = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.visits.append(("POST", self.path, data))
        if self.path == "/empty":
            self.reply(503, "text/plain", b"")
        else:
            self.reply(502, "application/octet-stream", b"\x00\x01\x02")

    def do_GET(self):
        if self.path == "/favicon.ico":
            return self.reply(204, "text/plain", b"")
        self.server.visits.append(self.path)
        # Each ordinary link first returns the same error as the preceding
        # form. A deliberate GET retry must reach the next document.
        if self.server.visits.count(self.path) == 1:
            if self.path == "/second":
                return self.reply(503, "text/plain", b"")
            if self.path == "/done":
                return self.reply(502, "application/octet-stream", b"\x00\x01\x02")
        if self.path == "/done":
            return self.reply(200, "text/html", b'<body style="background:#b87432">Done</body>')
        if self.path not in ("/first", "/second"):
            return self.send_error(404)
        first = self.path == "/first"
        target, link, color = ("/empty", "/second", "315c98") if first else ("/binary", "/done", "116796")
        html = f"""<!doctype html><title>Form</title><body style="background:#{color}">
            <form method="post" action="{target}">
              <input type="hidden" name="sample" value="one">
              <button type="submit" style="width:220px;height:80px">Submit once</button>
            </form>
            <div id="push" style="position:absolute;left:260px;top:20px;width:150px;height:60px">Push</div>
            <div id="prev" style="position:absolute;left:440px;top:20px;width:150px;height:60px">Back</div>
            <a href="{link}" style="position:absolute;left:610px;top:20px;width:140px;height:60px">Next</a>
            <script>
                const original = location.pathname;
                const form = document.querySelector("form");
                document.getElementById("push").addEventListener("click", () => {{
                    history.pushState({{step: 1}}, "", "/after-post");
                    if (location.pathname === "/after-post" && history.state.step === 1)
                        document.body.style.backgroundColor = "#623b81";
                }});
                document.getElementById("prev").addEventListener("click", () => history.back());
                window.addEventListener("popstate", event => {{
                    console.log("form-history-event", original);
                    if (location.pathname === original && event.state === null &&
                        form && document.querySelector("form") === form)
                        document.body.style.backgroundColor = "#24735c";
                }});
            </script>"""
        self.reply(200, "text/html", html.encode())


def exercise(args, server):
    qmp = str(args.output / "qmp")
    failures = []
    statuses = []
    with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def sample(name, color, arrows, point=None):
            if point:
                mouse(point, "left-down", "left-up")
            mouse((480, 360))
            deadline = time.monotonic() + 6
            while True:
                time.sleep(.5)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as image:
                    frame = image.convert("RGB")
                active = tuple(frame.crop((x-10, 63, x+10, 83)).convert("L").getextrema()[1] > 160
                               for x in (86, 122))
                pixel = frame.getpixel((440, 350))
                if pixel == tuple(bytes.fromhex(color)) and active == arrows:
                    break
                if time.monotonic() >= deadline:
                    failures.append(name)
                    break
            print(name, pixel, active, flush=True)
            return frame.crop((67, 674, 166, 691)).tobytes()

        guest.enter("touch /System/surf-console")
        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
        for index, (name, color) in enumerate([("empty", "315c98"), ("binary", "116796")]):
            before = sample(name + "-form", color, (bool(index), False), (155, 394) if index else None)
            mouse((160, 173), "left-down", "left-up")
            mouse((480, 360))
            deadline = time.monotonic() + 10
            while guest.log.read_bytes().count(b"reason=retained_response ") <= index:
                check(time.monotonic() < deadline, "Missing response phase")
                time.sleep(.2)
            time.sleep(1)
            status = sample(name + "-status", color, (bool(index), False))
            check(status != before, "No visible status change after POST")
            check(status not in statuses, "Identical status for 503 and 502")
            statuses.append(status)
            sample(name + "-push", "623b81", (True, False), (370, 168))
            sample(name + "-back", "24735c", (bool(index), True), (550, 168))
            mouse((720, 168), "left-down", "left-up")
            mouse((480, 360))
            deadline = time.monotonic() + 10
            while True:
                time.sleep(.5)
                capture(guest, name + "-get")
                with Image.open(args.output / f"{name}-get.png") as image:
                    frame = image.convert("RGB")
                if (frame.crop((67, 674, 166, 691)).tobytes() == status and
                        frame.getpixel((130, 394)) != frame.getpixel((440, 394))):
                    break
                check(time.monotonic() < deadline, "Missing GET retry button or different error status")
            time.sleep(1)
            target = "/done" if index else "/second"
            check(server.visits.count(target) == 1, "GET repeated before user action")
            print(name, "GET error matches POST status, one request before retry", flush=True)
        sample("done", "b87432", (True, False), (155, 394))
        time.sleep(1)
    log = guest.log.read_bytes()
    phases = re.findall(PREFIX + rb"state: tab=0 reason=retained_response phase=(\w+) loading=(\w+) ", log, re.M)
    events = re.findall(rb"\[surf-js\] form-history-event (/\w+)", log)
    print("Phases", phases, "popstate", events, "failed steps", failures, flush=True)
    check(server.visits == ["/first", ("POST", "/empty", b"sample=one"), "/second", "/second",
                            ("POST", "/binary", b"sample=one"), "/done", "/done"], "Unexpected form requests")
    check_form_log(log)
    check(not failures, "Unexpected history after POST")
    print("PASS one POST per form, script Back, both GET retries and final link")


if __name__ == "__main__":
    run_fixture(Fixture, exercise)
