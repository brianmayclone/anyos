#!/usr/bin/env python3
"""Loopback IPP test queues. Documents are discarded without rendering or output,
unless a test sets `Sink.keep` to a list, which then receives them."""

from http.server import BaseHTTPRequestHandler, HTTPServer
from struct import pack

FORMATS = {
    "/ps": (b"application/postscript",),
    "/pdf": (b"application/pdf",),
    "/both": (b"application/postscript", b"application/pdf"),
    "/pcl": (b"application/vnd.hp-PCL",),
    "/pclxl": (b"application/vnd.hp-PCLXL",),
    "/raster": (b"image/pwg-raster",),
}


def attribute(tag, name, value):
    return bytes([tag]) + b"".join(pack(">H", len(v)) + v for v in (name, value))


class Sink(BaseHTTPRequestHandler):
    keep = None

    def do_POST(self):
        formats = FORMATS.get(self.path)
        size = self.headers.get("Content-Length", "")
        if not formats or not size.isdecimal() or not 9 <= int(size) <= 9 * 1024 * 1024:
            self.send_error(400)
            return
        self.connection.settimeout(8)
        request = self.rfile.read(int(size))
        if len(request) != int(size) or request[:2] != b"\x01\x01":
            self.send_error(400)
            return
        body = b"\x01\x01\0\0" + request[4:8] + b"\x01"
        body += attribute(0x47, b"attributes-charset", b"utf-8")
        body += attribute(0x48, b"attributes-natural-language", b"en")
        if request[2:4] == b"\0\x0b" and request.endswith(b"document-format-supported\x03"):
            body += b"\x04"
            for i, fmt in enumerate(formats):
                body += attribute(0x49, b"" if i else b"document-format-supported", fmt)
        elif request[2:4] == b"\0\x02" and any(
            attribute(0x49, b"document-format", fmt) + b"\x03" in request for fmt in formats
        ):
            body += b"\x02" + attribute(0x21, b"job-id", pack(">I", 9))
            if self.keep is not None:
                self.keep.append(request[request.index(b"\x03", request.index(b"document-format")) + 1:])
        else:
            self.send_error(400)
            return
        body += b"\x03"
        self.send_response(200)
        self.send_header("Content-Type", "application/ipp")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


if __name__ == "__main__":
    with HTTPServer(("127.0.0.1", 0), Sink) as server:
        print("Loopback IPP test port", server.server_port, *FORMATS, flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            pass
