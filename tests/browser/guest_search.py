#!/usr/bin/env python3
"""Check an idle page's deferred search and a server-provided error document."""
import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from threading import Thread
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.requests.append(self.path)
        if self.path == "/":
            status = 200
            body = b"""<!doctype html>
            <form action="/unexpected"><input type="search" id="query" name="q"
               style="width:400px;height:60px"></form>
            <script>
            const query = document.getElementById("query");
            query.addEventListener("keydown", event => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                setTimeout(() => { location.href = "/search?q=" + query.value }, 20);
            });
            console.log("SEARCH_READY");
            </script>"""
        elif self.path == "/search?q=rust":
            status = 200
            body = b"""<!doctype html><body onload="location.replace('/result')"></body>"""
        elif self.path == "/result":
            status = 429
            body = b"""<!doctype html><title>Try later</title>
            <body style="background:#16745c">Rate limit reached</body>"""
        else:
            self.send_error(404)
            return
        self.send_response(status)
        self.send_header("Content-Type", "Text/HTML; charset=UTF-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args):
    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        server.requests = []
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            qmp = str(args.output / "qmp")
            with boot(args, args.disk, fresh=True, online=True, standard_user=True,
                      qmp=qmp, cpus=2) as guest, pointer(guest, qmp) as mouse:
                guest.open_terminal()
                enter(guest, f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/")
                guest.wait(rb"SEARCH_READY", 15)
                time.sleep(2)  # let both the animation and script pumps go idle
                capture(guest, "home")
                mouse((215, 155), "left-down", "left-up")
                time.sleep(.5)
                enter(guest, "rust")
                guest.wait(rb"nav done: tab=0 status=429", 8)
                time.sleep(1)
                capture(guest, "result")
                searches = [p for p in server.requests if p.startswith(("/search", "/unexpected"))]
                check(searches == ["/search?q=rust"], f"unexpected submissions {searches}")
                print("PASS one deferred search after Enter", flush=True)
                with Image.open(args.output / "result.png") as frame:
                    check(frame.getpixel((440, 350)) == (22, 116, 92), "missing HTML error page")
                print("PASS HTML error document", flush=True)
                mouse((84, 73), "left-down", "left-up")
                guest.wait(rb"SEARCH_READY", 8)
                time.sleep(.5)
                mouse((117, 73), "left-down", "left-up")
                guest.wait(rb"nav done: tab=0 status=429", 8)
                check(server.requests.count("/search?q=rust") == 1, "Back replayed the redirect")
                check(server.requests.count("/result") == 2, "Forward did not reopen the destination")
                print("PASS history skips the replaced page")
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--disk", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    exercise(args)
