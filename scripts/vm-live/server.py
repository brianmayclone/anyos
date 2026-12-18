#!/usr/bin/env python3
"""Read-only local viewer. Never connects to a VM monitor or executes commands."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ipaddress
import json
from pathlib import Path
import re
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "tests" / "compat"))
from vm_preview import runtime

ROOT = runtime()
ID = r"[0-9a-f]{20}"


def cards():
    now = time.time()
    items = []
    for path in ROOT.glob("*.json"):
        key = path.stem
        if not re.fullmatch(ID, key) or path.is_symlink():
            continue
        try:
            frame = ROOT / (key + ".png")
            stamp = path.stat().st_mtime
            if now - stamp > 120:
                path.unlink(missing_ok=True)
                frame.unlink(missing_ok=True)
                continue
            data = json.loads(path.read_text())
            mtime = frame.stat().st_mtime_ns if frame.is_file() and not frame.is_symlink() else None
            age = max(0, now - mtime / 1e9) if mtime else None
            running = now - stamp < 6
            items.append(dict(id=key, name=data["name"], group=data["group"],
                              uptime=int(max(0, stamp - data["started"])), running=running,
                              age=age, live=running and age is not None and age < 4 and not data.get("snapshot"),
                              frame=f"frame/{key}.png?v={mtime}" if mtime else None))
        except (OSError, KeyError, ValueError, TypeError):
            continue
    return sorted(items, key=lambda x: (not x["running"], x["group"], x["name"], x["id"]))


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        if self.headers.get("Host", "").split(":")[0] != self.server.server_address[0]:
            return self.send_error(403)
        if self.headers.get("Sec-Fetch-Site") == "cross-site":
            return self.send_error(403)
        path = self.path.partition("?")[0]
        try:
            if path == "/":
                payload, kind = (HERE / "index.html").read_bytes(), "text/html; charset=utf-8"
            elif path == "/api/vms":
                (ROOT / "watching").touch()
                payload, kind = json.dumps({"vms": cards()}).encode(), "application/json"
            elif match := re.fullmatch(r"/frame/(" + ID + r")\.png", path):
                frame = ROOT / (match[1] + ".png")
                if frame.is_symlink() or time.time() - frame.with_suffix(".json").stat().st_mtime > 120:
                    return self.send_error(404)
                payload, kind = frame.read_bytes(), "image/png"
            else:
                return self.send_error(404)
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Cross-Origin-Resource-Policy", "same-origin")
            self.send_header("Content-Security-Policy", "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'")
            self.end_headers()
            self.wfile.write(payload)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except FileNotFoundError:
            self.send_error(404)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bind", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8792)
    parser.add_argument("--allow", default="127.0.0.0/8")
    args = parser.parse_args()
    network = ipaddress.IPv4Network(args.allow)
    host = ipaddress.IPv4Address(args.bind)
    if host not in network or not network.is_private or host.is_unspecified:
        parser.error("Use a private interface address and its local subnet")

    class Server(ThreadingHTTPServer):
        def verify_request(self, sock, client):
            sock.settimeout(5)
            return ipaddress.IPv4Address(client[0]) in network

    with Server((str(host), args.port), Handler) as server:
        ROOT.mkdir(mode=0o700, exist_ok=True)
        (ROOT / "enabled").touch()
        try:
            server.serve_forever()
        finally:
            (ROOT / "enabled").unlink(missing_ok=True)


if __name__ == "__main__":
    main()
