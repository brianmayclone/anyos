#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""HTTP peer for windows_winhttp.c and windows_internet.c. Run on the host: winhttp_server.py [PORT]"""
import sys, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def answer(self, status, body=b"", **fields):
        self.send_response(status)
        for key, value in fields.items():
            for item in value if isinstance(value, list) else [value]:
                self.send_header(key.replace("_", "-"), item)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def handle_any(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        path = self.path
        echo = f"{self.command} {path} {self.headers.get('X-Probe', '-')} ".encode() + body
        if path == "/moved":
            self.answer(302, Location="/dir/page?x=1#part")
        elif path == "/dir/page?x=1":
            self.answer(301, Location="other")
        elif path == "/repeat":
            self.answer(307, Location="//%s/echo" % self.headers["Host"])
        elif path == "/loop":
            self.answer(302, Location="/loop")
        elif path == "/passport":
            self.answer(302, Location="/echo", WWW_Authenticate="Passport1.4 ct=1")
        elif path == "/private":
            if self.headers.get("Authorization") == "Basic dXNlcjpwYXNz":
                self.answer(200, b"open")
            else:
                self.answer(401, WWW_Authenticate=['Digest realm="a, Basic b"', 'Negotiate, Basic realm="x"'])
        elif path == "/cookies/set":
            self.answer(302, Location="/cookies/show", Set_Cookie=[
                "sid=1; Path=/cookies; HttpOnly", "root=2; Path=/", "gone=3; Max-Age=0",
                "late=4; Expires=Sunday, 09-Nov-94 08:49:37 GMT", "safe=5; Secure", "alien=6; Domain=example.com"])
        elif path == "/cookies/show" or path == "/show":
            self.answer(200, self.headers.get("Cookie", "none").encode())
        elif path == "/slow":
            time.sleep(1)
            self.answer(200, b"late")
        elif path == "/large":
            self.answer(200, bytes(i % 251 for i in range(300000)))
        else:
            self.answer(200, echo, Set_Cookie=["a=1", "b=2"])

    do_GET = do_POST = do_PUT = do_HEAD = handle_any


ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8791), Handler).serve_forever()
