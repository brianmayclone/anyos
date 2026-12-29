#!/usr/bin/env python3
"""Exercise a user-opened tab across a reload with two local HTTP origins."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import threading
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
        self.server.visits.append(self.path)
        print("request", self.server.role, self.path, flush=True)
        if self.path == "/first":
            body = """<!doctype html><body style="background:#315c98">
            <button style="width:250px;height:120px" id="open-tab">Open</button>
            <button style="width:250px;height:120px" onclick="count=0;child=window.open(target+'/page','_blank')">Inline</button>
            <br><button style="width:250px;height:120px" id="detached">No opener</button>
            <button style="width:250px;height:120px" id="policy">Policy</button>
            <script>
            var child, target = 'ORIGIN', count = 0;
            document.getElementById("open-tab").onclick = function() { child = window.open(target+"/page","_blank"); };
            document.getElementById("detached").onclick = function() {
                const tab = window.open(target+'/detached','_blank','noopener');
                document.body.style.backgroundColor = tab === null ? '#196f86' : '#ff0000';
            };
            document.getElementById("policy").onclick = function() {
                child = window.open(target+'/policy','_blank');
                document.body.style.backgroundColor = child ? '#78512b' : '#ff0000';
            };
            window.addEventListener('message', e => {
                console.log('opener-check',e.source === child,e.origin === target,e.data === 'ready',count);
                if (e.source !== child || e.origin !== target || e.data !== 'ready') {
                    document.body.style.backgroundColor = '#ff0000';
                    return;
                }
                count++;
                e.source.postMessage('reply'+count, target);
                document.body.style.backgroundColor = count === 2 ? '#24735c' : '#000000';
            });
            </script>"""
        elif self.path == "/page":
            body = """<!doctype html><body style="background:#000000">
            <button style="width:250px;height:120px" onclick="window.close()">Close</button>
            <script>
            window.addEventListener('message', e => {
                console.log('child-check',e.origin === 'ORIGIN',e.source === window.opener,e.data);
                if (e.origin === 'ORIGIN' && e.source === window.opener) {
                    if (e.data === 'reply1') document.body.style.backgroundColor = '#b87432';
                    if (e.data === 'reply2') document.body.style.backgroundColor = '#623b81';
                }
            });
            console.log('child-ready',window.opener !== null);
            window.opener.postMessage('ready','ORIGIN');
            </script>"""
        elif self.path in ("/detached", "/policy"):
            color = "395d84" if self.server.visits.count(self.path) == 1 else "927834"
            body = """<!doctype html><body style="background:#000000">
            <button style="width:250px;height:120px" onclick="window.close()">Close</button>
            <script>
            console.log('isolated-tab', window.opener === null);
            document.body.style.backgroundColor = window.opener === null ? '#COLOR' : '#ff0000';
            </script>""".replace("COLOR", color)
        else:
            self.send_error(404)
            return
        data = body.replace("ORIGIN", f"http://10.0.2.2:{self.server.other_port}").encode()
        self.send_response(200)
        # A reload without COOP must not restore a severed opener.
        if self.path == "/policy" and self.server.visits.count(self.path) == 1:
            self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def exercise(args, server):
    qmp = str(args.output / "qmp")
    with HTTPServer(("127.0.0.1", 0), Fixture) as child:
        child.visits = []
        server.role, child.role = "parent", "child"
        server.other_port, child.other_port = child.server_port, server.server_port
        threading.Thread(target=child.serve_forever, daemon=True).start()
        try:
            with boot(args, args.image, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
                guest.enter("touch /System/surf-console")
                guest.enter(f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/first")
                for name, point, color in [
                    ("parent", None, "315c98"),
                    ("reply1", (200, 200), "b87432"),
                    ("reply2", (158, 73), "623b81"),
                    ("returned", (200, 200), "24735c"),
                    ("inline-reply1", (400, 200), "b87432"),
                    ("inline-reply2", (158, 73), "623b81"),
                    ("inline-returned", (200, 200), "24735c"),
                    ("detached", (200, 290), "395d84"),
                    ("detached-reload", (158, 73), "927834"),
                    ("detached-return", (200, 200), "196f86"),
                    ("policy", (400, 290), "395d84"),
                    ("policy-reload", (158, 73), "927834"),
                    ("policy-return", (200, 200), "78512b"),
                ]:
                    if point:
                        mouse(point, "left-down", "left-up")
                    mouse((480, 360))
                    if name in ("reply1", "reply2", "inline-reply1", "inline-reply2"):
                        expected = {"reply1": 1, "reply2": 2, "inline-reply1": 3, "inline-reply2": 4}[name]
                        deadline = time.monotonic() + 10
                        while len(child.visits) < expected:
                            check(time.monotonic() < deadline, f"{name}: missing child request")
                            time.sleep(.1)
                    deadline = time.monotonic() + (45 if point is None else 10)
                    while True:
                        time.sleep(.5)
                        capture(guest, name)
                        with Image.open(args.output / f"{name}.png") as image:
                            pixel = image.convert("RGB").getpixel((700, 450))
                        if pixel == tuple(bytes.fromhex(color)):
                            print(name, pixel, flush=True)
                            break
                        check(time.monotonic() < deadline, f"{name}: got {pixel}, expected {color}")
        finally:
            child.shutdown()
        check(server.visits == ["/first"], "Unexpected parent navigation")
        expected_paths = ["/page"] * 4 + ["/detached"] * 2 + ["/policy"] * 2
        check(child.visits == expected_paths, "Expected one initial load and one reload per child")
    log = (args.output / "verify.log").read_bytes()
    events = [line.partition(b"[surf-js] ")[2] for line in log.splitlines()]
    events = [event for event in events if event.startswith((b"child-ready", b"opener-check", b"child-check", b"isolated-tab"))]
    expected_events = [
        b"child-ready true", b"opener-check true true true 0", b"child-check true true reply1",
        b"child-ready true", b"opener-check true true true 1", b"child-check true true reply2",
    ]
    check(events == expected_events * 2 + [b"isolated-tab true"] * 4, "Unexpected opener or child message sequence")
    print("PASS DOM and inline clicks, child reload and close, both origins, noopener and COOP")


if __name__ == "__main__":
    run_fixture(Fixture, exercise)
