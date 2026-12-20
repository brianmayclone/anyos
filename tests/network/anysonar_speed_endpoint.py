"""Private anySonar HTTP speed endpoint for isolated acceptance tests.

Run on loopback by default. GET streams 4 MiB of identity-encoded data. POST
consumes the declared payload with a bounded read timeout and confirms 204.
No files or client data are retained.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import argparse

class Handler(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.0'
    def do_GET(self):
        self.connection.settimeout(5)
        count = 4 * 1024 * 1024
        self.send_response(200)
        self.send_header('Content-Type', 'application/octet-stream')
        self.send_header('Content-Length', str(count))
        self.end_headers()
        block = bytes(range(256)) * 64
        try:
            for _ in range(count // len(block)):
                self.wfile.write(block)
        except (BrokenPipeError, ConnectionResetError, TimeoutError):
            pass
    def do_POST(self):
        self.connection.settimeout(5)
        try:
            remaining = int(self.headers.get('Content-Length', '-1'))
            if not 0 <= remaining <= 32 * 1024 * 1024:
                self.send_error(413)
                return
            while remaining:
                data = self.rfile.read(min(65536, remaining))
                if not data:
                    self.send_error(400)
                    return
                remaining -= len(data)
            self.send_response(204)
            self.send_header('Content-Length', '0')
            self.end_headers()
        except (ValueError, TimeoutError, ConnectionError):
            self.close_connection = True
    def log_message(self, *_):
        pass

if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--host', default='127.0.0.1')
    parser.add_argument('--port', type=int, default=18080)
    args = parser.parse_args()
    ThreadingHTTPServer((args.host, args.port), Handler).serve_forever()
