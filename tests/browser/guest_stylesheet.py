#!/usr/bin/env python3
"""Check Surf stylesheet completion, imported rules, empty stylesheets and HTTP errors."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        files = {
            "/home": """<!doctype html><title>Stylesheet events</title>
            <body><p id="result">Waiting for stylesheets</p>
            <script>
            let count = 0;
            function request(path, expected) {
                const link = document.createElement('link');
                link.setAttribute('rel', 'stylesheet');
                link.setAttribute('href', path);
                function done(event) {
                    console.log(path, event.type);
                    count += event.type === expected && event.target === link ? 1 : -100;
                    const out = document.getElementById('result');
                    out.textContent = 'Events: ' + count;
                    out.className = count === 4 ? 'success' : 'waiting';
                }
                link.addEventListener('load', done);
                link.onerror = done;
                document.head.appendChild(link);
            }
            request('/theme.css', 'load');
            request('/empty.css', 'load');
            request('/missing.css', 'error');
            request('/wrong.html', 'error');
            </script></body>""",
            "/theme.css": '@import url("/inner.css");',
            "/inner.css": ".success { height: 300px; background-color: #598277; }",
            "/empty.css": "",
            "/wrong.html": "<html>Not a stylesheet</html>",
        }
        if self.path not in files:
            self.send_error(404)
            return
        body = files[self.path].encode()
        self.send_response(200)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Type", "text/html" if self.path in ("/home", "/wrong.html") else "text/css")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args, port):
    disk = args.output / "guest.qcow2"
    files = [(args.surf, "/Applications/Surf.app/Surf")] if args.surf else []
    overlay(ROOT / "current", disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, standard_user=True, qmp=qmp) as guest, \
            pointer(guest, qmp) as mouse:
        guest.open_terminal()
        enter(guest, f"/Applications/Surf.app http://10.0.2.2:{port}/home")
        mouse((480, 360))
        time.sleep(4)
        capture(guest, "events")
        frame = Image.open(args.output / "events.png").convert("RGB")
        check(frame.getpixel((340, 300)) == (89, 130, 119), "stylesheet events or imported CSS missing")
    print("PASS load, empty CSS, nested style and error")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with HTTPServer(("127.0.0.1", 0), Fixture) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(args, server.server_port)
        finally:
            server.shutdown()
