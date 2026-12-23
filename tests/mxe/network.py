#!/usr/bin/env python3
"""Server for the network test: network.py COMMAND... runs the command with
its port as the last argument. The port after it speaks TLS with a certificate
that nobody trusts."""
import gzip
import http.server
import ssl
import subprocess
import sys
import tempfile
import threading
import time


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def reply(self, status, body=b"", **fields):
        self.send_response(status)
        for name, value in {"Content-Length": len(body), "Content-Type": "text/plain", **fields}.items():
            self.send_header(name.replace("_", "-"), str(value))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        try:
            if self.path == "/slow":
                time.sleep(3)
            match self.path:
                case "/hello" | "/slow": self.reply(200, b"hello")
                case "/move": self.reply(302, Location="/hello")
                case "/loop": self.reply(302, Location="/loop")
                case "/file": self.reply(302, Location="file:///etc/hostname")
                case "/zip": self.reply(200, gzip.compress(b"x" * 100000), Content_Encoding="gzip")
                case "/big": self.reply(200, b"0123456789" * 300000)
                case _: self.reply(404, b"none")
        except OSError:
            pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.reply(200, b"POST " + self.headers["X-Test"].encode() + b" " + body)


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 64

    def handle_error(self, *_):
        pass


def pair():
    while True:
        first = Server(("127.0.0.1", 0), Handler)
        try:
            return first, Server(("127.0.0.1", first.server_port + 1), Handler)
        except (OSError, OverflowError):
            first.server_close()


with tempfile.TemporaryDirectory() as folder:
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
                    "-keyout", f"{folder}/key", "-out", f"{folder}/cert"], check=True, capture_output=True)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(f"{folder}/cert", f"{folder}/key")
    plain, secure = pair()
    secure.socket = context.wrap_socket(secure.socket, server_side=True)
    for server in (plain, secure):
        threading.Thread(target=server.serve_forever, daemon=True).start()
    sys.exit(subprocess.run([*sys.argv[1:], str(plain.server_port)], timeout=60).returncode)
