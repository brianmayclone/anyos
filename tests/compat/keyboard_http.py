#!/usr/bin/env python3
"""Exercise the German guest keymap through a case-sensitive HTTP request.

Use --image with the shared UEFI disk. The HTTP fixture listens on loopback
and the guest reaches it via QEMU user networking.
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
from threading import Thread

from linux_gui import boot, parser
from run import check

REQUEST = "/AnyOS-YzZy?Name=ABC&Count=2"


class Endpoint(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.received = self.path
        self.send_response(200 if self.path == REQUEST else 404)
        self.send_header("Content-Length", "4")
        self.end_headers()
        self.wfile.write(b"test")


def main():
    cli = parser()
    args = cli.parse_args()
    if not args.image:
        cli.error("provide --image with a fresh desktop and German keyboard layout")
    args.output.mkdir(parents=True, exist_ok=True)
    with HTTPServer(("127.0.0.1", 0), Endpoint) as server:
        server.received = None
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            with boot(args, args.image, online=True, fresh=True) as guest:
                url = f"http://10.0.2.2:{server.server_port}{REQUEST}"
                try:
                    guest.command(f"wget -O /tmp/keys {url}", timeout=25)
                    check(server.received == REQUEST, f"received {server.received!r}")
                finally:
                    guest.screenshot("wget")
        finally:
            server.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
