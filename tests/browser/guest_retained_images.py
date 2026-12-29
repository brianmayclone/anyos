#!/usr/bin/env python3
"""Hold images through a failed submission and check the retained document."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import re
from threading import Event
import time

from PIL import Image

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from linux_gui import parser
from return_log import check_return_log

SIZE = 24
IMAGES = [f"/tile{i}.png" for i in range(20)]
COLORS = {path: (23, 152 + i, 85) for i, path in enumerate(IMAGES)}


NEW = "/new.png"
NEW_COLOR = (204, 76, 33)


class Fixture(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, mime, body):
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if body:
            self.wfile.write(body)

    def do_GET(self):
        if self.path == "/favicon.ico":
            return self.reply(204, "text/plain", b"")
        self.server.visits.append(self.path)
        if self.path == "/first":
            tiles = ""
            for i, path in enumerate(IMAGES):
                mode = "eager" if i < self.server.early else "lazy"
                tiles += f'<img loading="{mode}" width="{SIZE}" height="{SIZE}" src="{path}">'
            html = f"""<!doctype html><title>Pictures</title><body style="background:#315c98">
                <form method="post" action="/submit">
                <input type="hidden" name="sample" value="one">
                <button style="width:220px;height:80px" type="submit">Submit once</button>
                </form><div>{tiles}</div>"""
            return self.reply(200, "text/html", html.encode())
        if self.path == NEW:
            return self.reply(200, "image/png", self.server.png[NEW])
        if self.path not in IMAGES:
            return self.send_error(404)
        self.server.started.set()
        if not self.server.release.wait(45):
            return self.send_error(504)
        try:
            self.reply(200, "image/png", self.server.png[self.path])
        except (BrokenPipeError, ConnectionResetError):
            # A worker may already have cancelled an old-generation request.
            pass

    def do_POST(self):
        data = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.server.visits.append(("POST", self.path, data))
        if self.server.case == "replace":
            self.reply(200, "text/html", b'<!doctype html><title>New</title><body style="background:#623b81"><img src="/new.png">')
        elif self.server.case == "binary":
            self.reply(502, "application/octet-stream", b"\x00\x01\x02")
        else:
            self.reply(503, "text/plain", b"")


def exercise(args, server):
    server.case = args.case
    server.early = 2 if args.early else 0
    replace = args.case == "replace"
    status = {"replace": 200, "binary": 502, "empty": 503}[args.case]
    colors = {**COLORS, NEW: NEW_COLOR}
    expected = ([0] * len(IMAGES) + [SIZE * SIZE] if replace else
                [SIZE * SIZE] * len(IMAGES) + [0])
    server.started, server.release = Event(), Event()
    server.png = {}
    for path, color in colors.items():
        buf = BytesIO()
        Image.new("RGB", (SIZE, SIZE), color).save(buf, "PNG")
        server.png[path] = buf.getvalue()
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def pixels(name):
            capture(guest, name)
            with Image.open(args.output / f"{name}.png") as image:
                rgb = image.convert("RGB")
                counts = {color: n for n, color in rgb.getcolors(rgb.width * rgb.height)}
                return [counts.get(color, 0) for color in colors.values()]

        guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
        try:
            check(server.started.wait(15), "No image request")
            time.sleep(1)
            check(not any(pixels("before")), "Early tile")
            mouse((160, 173), "left-down", "left-up")
            mouse((800, 420))
            deadline = time.monotonic() + 20
            marker = b"reason=retained_response phase=interactive"
            while True:
                log = guest.log.read_bytes()
                if replace and log.count(b"reason=after_queue_images ") == 2:
                    break
                if not replace and marker in log:
                    break
                check(time.monotonic() < deadline, "Missing response phase")
                time.sleep(.2)
            print("held", server.visits, flush=True)
            check(not any(pixels("held")[:-1]), "Old image arrived before release")
            released_at = len(server.visits)
        finally:
            server.release.set()
        deadline = time.monotonic() + 15
        while True:
            time.sleep(.5)
            count = pixels("after")
            if count == expected or time.monotonic() >= deadline:
                break
        time.sleep(1)
        count = pixels("settled")
        print("final pixels", count, "visits", server.visits, flush=True)
    log = guest.log.read_bytes()
    check_return_log(log, (200, status))
    check([v for v in server.visits if v not in IMAGES and v != NEW] == ["/first", ("POST", "/submit", b"sample=one")],
          "Unexpected document or form request")
    states = re.findall(rb"reason=(?:after_queue_images|after_image_done|retained_response) .*?deferred_images=(\d+) inflight_images=(\d+)", log)
    print("deferred and inflight", states, flush=True)
    initial = log.split(b"nav done: tab=0 status=")[1]
    batches = re.findall(rb"submitted \d+ deferred image.*remaining=(\d+) inflight=(\d+)", initial)
    check(bool(batches), "No original image batch")
    queued, active = map(int, batches[-1])
    early = server.early
    summary = re.search(rb"image queue summary: total=(\d+) immediate=(\d+) deferred=(\d+)", initial)
    check(summary and tuple(map(int, summary.groups())) == (len(IMAGES), early, len(IMAGES) - early),
          "Unexpected pre-layout image selection")
    check(queued > 0 and active > 0 and queued + active + early == len(IMAGES), "Expected both image groups")
    print("original queued", queued, "submitted", active, "early", early, "released at", released_at, flush=True)
    completed = re.findall(rb"image done: tab=0 src=(/tile\d+\.png|/new\.png) bytes=\d+ priority=\w+ gen=(\d+)", log)
    wanted = [NEW] if replace else IMAGES
    check(all(path in server.visits for path in wanted), "Missing image request")
    check(sorted(completed) == sorted((path.encode(), b"2") for path in wanted),
          "Unexpected tile completions or generation")
    if replace:
        check(not any(path in IMAGES for path in server.visits[released_at:]), "Old image requested after release")
    else:
        check(NEW not in server.visits, "Unexpected replacement image")
    check(states[-1] == (b"0", b"0"), "Unfinished image queue")
    if early:
        immediate = re.findall(rb"reason=(?:after_queue_images|after_image_done|retained_response) .*?early_images=(\d+)", log)
        check(immediate and immediate[0] == b"2" and immediate[-1] == b"0", "Unexpected immediate queue")
    check(count == expected, "Unexpected image pixels")
    print("PASS", args.case, "one POST, expected pictures and empty queues")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--case", choices=("empty", "binary", "replace"), default="empty")
    cli.add_argument("--early", action="store_true", help="Start two images before layout")
    run_fixture(Fixture, exercise, ThreadingHTTPServer, cli=cli)
