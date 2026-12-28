#!/usr/bin/env python3
"""Check an idle page's deferred search and a server-provided error document."""
import argparse
import gzip
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Barrier, BrokenBarrierError, Thread
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        self.server.requests.append(self.path)
        self.rfile.read(int(self.headers.get("Content-Length", "0")))
        self.send_response(200)
        self.send_header("Content-Length", "12")
        self.end_headers()
        self.wfile.write(b"short")
        self.close_connection = True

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
        elif self.path == "/sheet.svg":
            body = b"""<svg xmlns="http://www.w3.org/2000/svg" width="128" height="36">
                <rect width="128" height="36" fill="#ff0000"/>
                <rect x="48" width="36" height="36" fill="#0000ff"/></svg>"""
            self.send_response(200)
            self.send_header("Content-Type", "image/svg+xml")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        elif self.path == "/xhr":
            status = 200
            body = b"""<!doctype html><body><script>
                let count = 0, dispatched = false;
                function get(path) {
                    const x = new XMLHttpRequest();
                    x.open("GET", path, true);
                    x.onload = () => {
                        if (dispatched && x.responseText === "concurrent" && ++count === 2)
                            console.log("XHR_BOTH_COMPLETE");
                    };
                    x.send();
                }
                get("/xhr-a");
                get("/xhr-b");
                dispatched = true;
                console.log("XHR_DISPATCHED");
                </script>"""
        elif self.path in ("/xhr-a", "/xhr-b"):
            status = 200
            try:
                self.server.xhr_pair.wait(timeout=4)
                body = b"concurrent"
            except BrokenBarrierError:
                body = b"serial"
        elif self.path == "/scripts":
            status = 200
            body = b"""<!doctype html><head></head><body><script>
                const input = document.createElement('input');
                const missing = input.dir.length === 0;
                input.dir = 'RTL';
                if (missing && input.dir === 'rtl' && input.getAttribute('dir') === 'RTL')
                    console.log('DIRECTION_REFLECTED');
                window.runs = 0;
                let good = document.createElement('script');
                let bad = document.createElement('script');
                document.head.appendChild(good);
                document.head.appendChild(bad);
                good.addEventListener('load', () => {
                    if (window.runs === 1) console.log('SCRIPT_LOADED_ONCE');
                });
                bad.onerror = () => console.log('SCRIPT_MIME_REFUSED');
                setTimeout(() => {
                    good.src = '/late.js';
                    good.src = '/repeat.js';
                    bad.setAttribute('src', '/wrong.js');
                }, 50);
                </script>"""
        elif self.path in ("/late.js", "/wrong.js"):
            body = b"window.runs++"
            self.send_response(200)
            mime = "application/x-javascript; charset=utf-8" if self.path == "/late.js" else "text/html"
            self.send_header("Content-Type", mime)
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        elif self.path == "/busy":
            status = 200
            body = b"""<!doctype html><form action="/busyfind">
                <input type="search" name="q" value="rust" style="width:360px;height:60px"></form>
                <script>
                setTimeout(function() {
                    const start = Date.now();
                    while (Date.now() - start < 2300) {}
                    console.log("BUSY_END");
                }, 1500);
                console.log("BUSY_READY");
                </script>"""
        elif self.path == "/busyfind?q=rust":
            status = 200
            body = b"""<!doctype html><script>console.log("BUSY_SUBMITTED")</script>"""
        elif self.path == "/repeat":
            status = 200
            body = b"""<!doctype html><style>
                #logo{position:absolute;left:450px;top:0;width:18px;height:18px;overflow:hidden}
                #logo::after{display:inline-block;position:relative;content:url(/sheet.svg);
                    transform-origin:-48px 0;transform:scale(.5)}
                </style><div id="logo"></div><form id="lookup" method="get" action="/find?q=prior">
                <div style="display:none"><input type="hidden" name="scope" value="all"></div>
                <input type="search" name="q" style="width:360px;height:60px">
                <input type="hidden" name="skip" disabled value="ignored">
                <input type="hidden" name="skip" form="absent" value="ignored">
                <input type="hidden" name="scope" value="local"></form>
                <input type="hidden" form="lookup" name="mode" value="list">
                <script>console.log("REPEAT_READY")</script>"""
        elif self.path.startswith("/find?"):
            status = 200
            body = b"""<!doctype html><body><main></main><script>
                console.log("REPEAT_DONE");
                const row = document.createElement("template");
                row.innerHTML = "<span>[[label]]</span>";
                const label = row.content.firstChild.firstChild;
                const results = document.querySelector("main");
                label.nodeValue = "First";
                results.appendChild(row.content.cloneNode(true));
                label.nodeValue = "Second";
                results.appendChild(document.importNode(row.content, true));
                if (results.textContent === "FirstSecond")
                    console.log("RESULT_LABELS_UPDATED");
                </script>"""
        elif self.path == "/form":
            status = 200
            body = b"""<!doctype html><form id="form" action="/post" method="post">
                <input name="field" value="one"></form>
                <script>document.getElementById("form").submit()</script>"""
        elif self.path == "/search?q=rust":
            status = 200
            body = b"""<!doctype html><body onload="location.replace('/result')"></body>"""
        elif self.path == "/result" and self.server.requests.count("/result") >= 3:
            self.send_response(200)
            if self.server.requests.count("/result") == 3:
                corrupt = b"\x1f\x8b\x08invalid"
                self.send_header("Content-Encoding", "gzip")
                self.send_header("Content-Length", str(len(corrupt)))
            else:
                corrupt = b"4\r\ntest\r\n"  # missing the final zero chunk
                self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            self.wfile.write(corrupt)
            self.close_connection = True
            return
        elif self.path == "/result":
            status = 429
            body = b"""<!doctype html><title>Try later</title>
            <body style="background:#16745c">Rate limit reached</body>"""
        else:
            self.send_error(404)
            return
        self.send_response(status)
        self.send_header("Content-Type", "Text/HTML; charset=UTF-8")
        if self.path == "/" and self.server.requests.count("/") == 1:
            compressed = gzip.compress(body)
            self.send_header("Content-Encoding", "gzip")
            self.send_header("Content-Length", str(len(compressed)))
            self.end_headers()
            self.wfile.write(compressed[:-15])
            self.close_connection = True
            return
        if self.path == "/":
            self.server.home_encoding = self.headers.get("Accept-Encoding")
        if self.path.startswith("/search?"):
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            for chunk in (body[:8], body[8:]):
                self.wfile.write(b"%x;test=yes\r\n%s\r\n" % (len(chunk), chunk))
            self.wfile.write(b"0\r\nX-Test: done\r\n\r\n")
            return
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def exercise(args):
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.requests = []
        server.xhr_pair = Barrier(2)
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            qmp = str(args.output / "qmp")
            with boot(args, args.disk, fresh=True, online=True, standard_user=True,
                      qmp=qmp, cpus=2) as guest, pointer(guest, qmp) as mouse:
                guest.open_terminal()
                enter(guest, f"/Applications/Surf.app http://10.0.2.2:{server.server_port}/")
                guest.wait(rb"SEARCH_READY", 15)
                check(server.requests.count("/") == 2 and server.home_encoding == "identity",
                      "expected one uncompressed retry after a truncated response")
                print("PASS one retry after truncated gzip", flush=True)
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
                mouse((152, 73), "left-down", "left-up")
                guest.wait(rb"rejecting incomplete GET response", 8)
                check(server.requests.count("/result") == 4, "expected exactly one retry")
                print("PASS malformed gzip and short chunked retry rejected")
                mouse((395, 73), "left-down", "left-up")
                guest.key("ctrl-a")
                enter(guest, f"http://10.0.2.2:{server.server_port}/form")
                guest.wait(rb"rejecting incomplete form response", 8)
                check(server.requests.count("/post") == 1, "unexpected form retry")
                print("PASS incomplete form response did not replay POST")
                mouse((395, 73), "left-down", "left-up")
                guest.key("ctrl-a")
                enter(guest, f"http://10.0.2.2:{server.server_port}/repeat")
                guest.wait(rb"REPEAT_READY", 8)
                for _ in range(12):
                    time.sleep(.25)
                    capture(guest, "generated")
                    with Image.open(args.output / "generated.png") as screen:
                        if screen.getpixel((521, 132))[:3] == (0, 0, 255):
                            break
                else:
                    raise AssertionError("generated image did not show the scaled blue region")
                check(server.requests.count("/sheet.svg") == 1, "expected one CSS image request")
                print("PASS generated image discovered after first layout and scaled before clipping")
                mouse((215, 155), "left-down", "left-up")
                time.sleep(.5)
                enter(guest, "rust")
                guest.wait(rb"REPEAT_DONE", 8)
                queries = [p for p in server.requests if p.startswith("/find?")]
                check(queries == ["/find?scope=all&q=rust&scope=local&mode=list"],
                      f"unexpected GET form data: {queries}")
                print("PASS GET form replaces old query with enabled controls in tree order")
                guest.wait(rb"RESULT_LABELS_UPDATED", 8)
                print("PASS cloned and imported search results retain their own updated labels")
                mouse((395, 73), "left-down", "left-up")
                guest.key("ctrl-a")
                enter(guest, f"http://10.0.2.2:{server.server_port}/busy")
                guest.wait(rb"BUSY_READY", 8)
                time.sleep(.65)
                mouse((160, 155), "left-down", "left-up")
                time.sleep(1.5)
                guest.key("ret")
                guest.wait(rb"BUSY_END", 12)
                guest.wait(rb"BUSY_SUBMITTED", 8)
                check(server.requests.count("/busyfind?q=rust") == 1, "expected exactly one submit")
                print("PASS Enter during worker callback submits once after DOM handoff")
                mouse((395, 73), "left-down", "left-up")
                guest.key("ctrl-a")
                enter(guest, f"http://10.0.2.2:{server.server_port}/scripts")
                guest.wait(rb"DIRECTION_REFLECTED", 10)
                print("PASS input.dir defaults to an empty string and reflects known values")
                guest.wait(rb"SCRIPT_LOADED_ONCE", 10)
                guest.wait(rb"SCRIPT_MIME_REFUSED", 10)
                scripts = [p for p in server.requests if p.endswith(".js")]
                check(sorted(scripts) == ["/late.js", "/wrong.js"], f"script requests: {scripts}")
                print("PASS connected script assigned src once and refused non-JavaScript MIME")
                start = guest.log.stat().st_size
                for attempt in (1, 2):
                    mouse((395, 73), "left-down", "left-up")
                    guest.key("ctrl-a")
                    enter(guest, f"http://10.0.2.2:{server.server_port}/xhr")
                    guest.wait(rb"XHR_DISPATCHED", 10)
                    guest.wait(rb"XHR_BOTH_COMPLETE", 10)
                    check(server.requests.count("/xhr-a") == server.requests.count("/xhr-b") == attempt,
                          "expected exactly two parallel XHR requests per document")
                    # The JS worker retires after 500 ms. Its network workers
                    # must remain eligible to service the next document.
                    time.sleep(1.0)
                    check(b"cascade-killed" not in guest.log.read_bytes()[start:],
                          "worker retirement terminated child threads")
                print("PASS parallel XHR survives JS worker retirement and a second navigation")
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
