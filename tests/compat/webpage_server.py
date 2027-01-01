#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Pages for windows_webpage.c. Listens on this computer only."""
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PAGES = {
    "/start": "<title>Start page</title><body style='font-family:sans-serif;background:#dbe9f7'>"
              "<h1>A page in the WebBrowser control</h1><form>Name <input value=Text> <button>Send</button></form>",
    "/leave": "<title>Leaving</title><script>setTimeout(()=>location='/redirect',300)</script>",
    "/bridge-start": """<title>Local start</title>
        <script>
        window.chrome.webview.addEventListener('message', event => {
            if (event.data === 'ping') window.chrome.webview.postMessage('pong');
        });
        window.addEventListener('load', () => window.chrome.webview.postMessage('ready'));
        </script>""",
    "/bridge-target": "<title>Local target</title>",
}


class Handler(BaseHTTPRequestHandler):
    def answer(self, code, text, headers=()):
        body = ("<!doctype html><meta charset=utf-8>" + text).encode()
        self.send_response(code)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/redirect":
            self.answer(302, "", [("Location", "wxe-done:answer?code=7")])
        elif self.path == "/bridge-hop":
            self.answer(302, "", [("Location", "/bridge-target")])
        elif self.path in PAGES:
            self.answer(200, PAGES[self.path])
        else:
            self.answer(404, "<title>Missing</title>Missing")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0))).decode()
        self.answer(200, f"<title>{body} {self.headers.get('X-Wxe', '-')}</title>")


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8795
    with ThreadingHTTPServer(("127.0.0.1", port), Handler) as server:
        server.serve_forever()
