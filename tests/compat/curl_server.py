#!/usr/bin/env python3
"""Answers for tests of bin/curl: python3 tests/compat/curl_server.py [PORT]

curl_guest.sh runs in anyOS, asks this server and sends the results back with
curl. They are compared here. The server listens on this computer only.
"""
import gzip
import socketserver
import sys
import time
import zlib

DATA = bytes(range(256)) * 4096
seen = {}

EXPECTED = """\
get|hello|200 0
head|HTTP/1.1 200 OK|200 0
form|POST application/x-www-form-urlencoded a=1&b=x+y|200 0
json|POST application/json {"a": 1}|200 0
query|GET /echo?z=0&a=1|200 0
method|DELETE|200 0
header|yes|200 0
user|Basic bWU6cGFzcw==|200 0
file form|name="f"; filename="small.txt"|200 0
pipe|POST application/x-www-form-urlencoded piped|200 0
no redirect||302 0
redirect|GET - -|200 0
redirect elsewhere|none none|200 0
307|POST x=1|200 0
loop||47
proto||1
chunks|abc0123456789|200 0
gzip|unpacked text|200 0
deflate|unpacked text|200 0
range|cdef|206 0
fail||404 22
fail with body|gone|404 22
retry|third time|200 0
time||28
broken||18
empty||52
refused||7
unknown host||6
bad address||3
bad option||2
big|same|200 0
resume|same|206 0
complete|same|416 0
upload|PUT 1048576 same|201 0
"""


class Answer(socketserver.StreamRequestHandler):
    def handle(self):
        line = self.rfile.readline().decode("latin-1").split()
        if len(line) != 3:
            return
        method, path, _ = line
        head = {}
        while (text := self.rfile.readline().decode("latin-1").strip()):
            name, _, value = text.partition(":")
            head[name.lower()] = value.strip()
        body = self.rfile.read(int(head.get("content-length", 0)))
        place = path.split("?")[0]
        if place == "/result":
            return self.result(body)
        kind = head.get("content-type", "")

        def send(content, status="200 OK", *more):
            if isinstance(content, str):
                content = content.encode()
            lines = [f"HTTP/1.1 {status}", f"Content-Length: {len(content)}", *more]
            self.wfile.write("\r\n".join(lines).encode() + b"\r\n\r\n" + (b"" if method == "HEAD" else content))

        def go(to, status=302):
            send("not shown", f"{status} Moved", f"Location: {to}")

        port = self.server.server_address[1]
        name = head["host"].split(":")[0]
        if place == "/hello":
            send("hello")
        elif place == "/echo":
            send(f"{method} {path}" if method == "GET" else f"{method} {kind} {body.decode()}".strip())
        elif place == "/header":
            send(head.get("x-test", "no"))
        elif place == "/user":
            send(head.get("authorization", "none"))
        elif place == "/form":
            send(next(l for l in body.decode().split("\r\n") if "filename" in l).partition("; ")[2])
        elif place == "/go":
            go("hop/../left")
        elif place == "/left":
            send(f"{method} {head.get('content-length', '-')} {kind or '-'}")
        elif place == "/go-elsewhere":
            # The same computer under another port is another server.
            go(f"http://{name}:{port + 1}/secrets")
        elif place == "/secrets":
            send(f"{head.get('authorization', 'none')} {head.get('cookie', 'none')}")
        elif place == "/go-307":
            go("/same", 307)
        elif place == "/same":
            send(f"{method} {body.decode()}")
        elif place == "/loop":
            go("/loop")
        elif place == "/chunks":
            self.wfile.write(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nab")
            time.sleep(0.2)
            self.wfile.write(b"c\r\nA;x=y\r\n0123456789\r\n0\r\nT: x\r\n\r\n")
        elif place == "/gzip":
            send(gzip.compress(b"unpacked text"), "200 OK", "Content-Encoding: gzip")
        elif place == "/deflate":
            send(zlib.compress(b"unpacked text"), "200 OK", "Content-Encoding: deflate")
        elif place == "/gone":
            send("gone", "404 Not Found")
        elif place == "/busy":
            seen[place] = seen.get(place, 0) + 1
            if seen[place] % 3:
                send("busy", "503 Busy")
            else:
                send("third time")
        elif place == "/slow":
            time.sleep(6)
        elif place == "/broken":
            self.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc")
        elif place in ("/letters", "/big"):
            data = b"abcdefgh" if place == "/letters" else DATA
            wanted = head.get("range", "").removeprefix("bytes=")
            if not wanted:
                return send(data)
            start, _, end = wanted.partition("-")
            start, end = int(start), min(int(end or len(data) - 1), len(data) - 1)
            if start >= len(data):
                return send("", "416 No", f"Content-Range: bytes */{len(data)}")
            send(data[start:end + 1], "206 Part", f"Content-Range: bytes {start}-{end}/{len(data)}")
        elif place == "/check":
            send("same" if body == DATA else f"different {len(body)}")
        elif place == "/up/big.bin":
            send(f"{method} {len(body)} {'same' if body == DATA else 'different'}", "201 Made")
        # Everything else, as /empty, gets no answer.

    def result(self, body):
        self.wfile.write(b"HTTP/1.1 204 Thanks\r\n\r\n")
        found = {}
        name = None
        for line in body.decode(errors="replace").splitlines():
            if line.startswith("## "):
                name = line[3:]
                found[name] = []
            elif name:
                found[name].append(line)
        good = 0
        for line in EXPECTED.splitlines():
            name, text, end = line.split("|")
            lines = found.get(name, [])
            right = lines and lines[-1].endswith(f"[{end}]") if " " in end else lines and lines[-1].endswith(f" {end}]")
            if right and text in "\n".join(lines):
                good += 1
            else:
                print(f"FAILED {name}: expected {text!r} [{end}], got {lines}", flush=True)
        print(f"{good} of {len(EXPECTED.splitlines())} right", flush=True)


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8896
    import threading

    threading.Thread(target=Server(("127.0.0.1", port + 1), Answer).serve_forever, daemon=True).start()
    Server(("127.0.0.1", port), Answer).serve_forever()
