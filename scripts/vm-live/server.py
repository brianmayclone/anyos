#!/usr/bin/env python3
"""Read-only local viewer. Never connects to a VM monitor or executes commands."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import fcntl
import ipaddress
import json
from pathlib import Path
import re
import sys
import time
from urllib.parse import parse_qs

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "tests" / "compat"))
from vm_preview import runtime
import chat
import usage

ROOT = runtime()
ID = r"[0-9a-f]{20}"


def cards(selected=None):
    now = time.time()
    items = []
    for path in ROOT.glob((selected or "*") + ".json"):
        key = path.stem
        if not re.fullmatch(ID, key) or path.is_symlink():
            continue
        try:
            frame = ROOT / (key + ".png")
            jpeg = path.with_suffix(".jpg")
            stamp = path.stat().st_mtime
            if now - stamp > 120:
                path.unlink(missing_ok=True)
                frame.unlink(missing_ok=True)
                jpeg.unlink(missing_ok=True)
                path.with_suffix(".focus").unlink(missing_ok=True)
                continue
            data = json.loads(path.read_text())
            mtime, frame = max(((f.stat().st_mtime_ns, f) for f in (frame, jpeg)
                                if f.is_file() and not f.is_symlink()), default=(None, frame))
            age = max(0, now - mtime / 1e9) if mtime else None
            running = now - stamp < 6
            items.append(dict(id=key, name=data["name"], group=data["group"],
                              uptime=int(max(0, stamp - data["started"])), running=running,
                              age=age, live=running and age is not None and age < 4 and not data.get("snapshot"),
                              frame=f"frame/{frame.name}?v={mtime}" if mtime else None))
        except (OSError, KeyError, ValueError, TypeError):
            continue
    return sorted(items, key=lambda x: (not x["running"], x["group"], x["name"], x["id"]))


def stream_info(key):
    for folder in ROOT.glob(key + "-????????"):
        if folder.is_symlink() or not re.fullmatch(ID + "-[a-z0-9_]{8}", folder.name):
            continue
        try:
            playlist = folder / "live.m3u8"
            if playlist.is_symlink() or time.time() - playlist.stat().st_mtime > 2:
                continue
            parts = re.findall(r"^live([0-9]+)\.m4s$", playlist.read_text(), re.M)
            if parts:
                return dict(path="video/" + folder.name + "/", latest=int(parts[-1]))
        except OSError:
            continue


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        hosts = self.headers.get_all("Host", [])
        if len(hosts) != 1 or hosts[0].lower() not in self.server.authorities:
            return self.send_error(403)
        path = self.path.partition("?")[0]
        landing = (path == "/" and self.headers.get("Sec-Fetch-Mode") == "navigate"
                   and self.headers.get("Sec-Fetch-Dest") == "document")
        if self.headers.get("Sec-Fetch-Site") == "cross-site" and not landing:
            return self.send_error(403)
        cache = "no-store"
        try:
            if path == "/":
                payload, kind = (HERE / "index.html").read_bytes(), "text/html; charset=utf-8"
            elif path in ("/chat.js", "/icons.js", "/awake.js", "/chat.css"):
                payload = (HERE / path[1:]).read_bytes()
                kind = ("text/javascript" if path.endswith("js") else "text/css") + "; charset=utf-8"
            elif path == "/api/chat":
                payload, kind = json.dumps(self.chat_page()).encode(), "application/json"
            elif match := re.fullmatch(r"/chat/picture/(" + ID + r")(/small)?", path):
                talk = getattr(self.server, "chat", None)
                found = talk and talk.picture(match[1], bool(match[2]))
                if not found:
                    return self.send_error(404)
                payload, kind = found
                cache = "private, max-age=86400, immutable"  # never changes
            elif path == "/api/vms":
                (ROOT / "watching").touch()
                payload, kind = json.dumps({"vms": cards()}).encode(), "application/json"
            elif match := re.fullmatch(r"/api/focus/(" + ID + r")", path):
                key = match[1]
                items = cards(key)
                if not items or not items[0]["running"]:
                    return self.send_error(404)
                # Only request a faster capture from an existing publisher.
                # No guest or monitor commands cross this interface.
                lease = ROOT / (key + ".focus")
                if lease.is_symlink():
                    return self.send_error(404)
                lease.touch()
                items[0]["video"] = stream_info(key)
                payload, kind = json.dumps(items[0]).encode(), "application/json"
            elif match := re.fullmatch(r"/video/((" + ID + r")-[a-z0-9_]{8})/(init\.mp4|live[0-9]{1,12}\.m4s)", path):
                folder = ROOT / match[1]
                part = folder / match[3]
                status = ROOT / (match[2] + ".json")
                if (folder.is_symlink() or part.is_symlink() or status.is_symlink()
                        or time.time() - status.stat().st_mtime > 6):
                    return self.send_error(404)
                payload, kind = part.read_bytes(), "video/mp4"
            elif match := re.fullmatch(r"/frame/(" + ID + r")\.(png|jpg)", path):
                frame = ROOT / (match[1] + "." + match[2])
                if frame.is_symlink() or time.time() - frame.with_suffix(".json").stat().st_mtime > 120:
                    return self.send_error(404)
                payload, kind = frame.read_bytes(), "image/jpeg" if match[2] == "jpg" else "image/png"
            else:
                return self.send_error(404)
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(payload)))
            self.send_header("Cache-Control", cache)
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Cross-Origin-Resource-Policy", "same-origin")
            self.send_header("Content-Security-Policy", "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src 'self' blob:; connect-src 'self'; frame-ancestors 'none'")
            self.end_headers()
            self.wfile.write(payload)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except FileNotFoundError:
            self.send_error(404)

    def chat_page(self):
        talk = getattr(self.server, "chat", None)
        if not talk:
            return dict(available=False, link=getattr(self.server, "chat_link", None))
        query = {name: values[0] for name, values in parse_qs(self.path.partition("?")[2]).items()}
        number = lambda name: int(query[name]) if query.get(name, "").isdecimal() else None
        return dict(talk.page(number("after"), number("before"), query.get("agent")), available=True,
                    usage=self.server.usage.now() if hasattr(self.server, "usage") else None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bind", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8792)
    parser.add_argument("--allow", default="127.0.0.0/8")
    parser.add_argument("--proxy-authority", help="Exact HTTPS host[:port] accepted on loopback")
    parser.add_argument("--chat", action="store_true", help="Show what the Claude Code sessions of this project say")
    parser.add_argument("--chat-link", help="HTTPS address of the listener that shows the chat")
    parser.add_argument("--private", action="append", default=[],
                        help="KEY=VALUE file whose values never appear in the chat")
    args = parser.parse_args()
    network = ipaddress.IPv4Network(args.allow)
    host = ipaddress.IPv4Address(args.bind)
    if host not in network or not network.is_private or host.is_unspecified:
        parser.error("Use a private interface address and its local subnet")

    if args.proxy_authority and (
        not host.is_loopback or not network.is_loopback or
        not re.fullmatch(r"[a-zA-Z0-9.-]+(:[0-9]{1,5})?", args.proxy_authority)
    ):
        parser.error("Proxy mode requires a loopback listener and an explicit authority")

    if args.chat and not host.is_loopback:
        parser.error("The chat needs a loopback listener, behind a proxy that knows its visitors")
    if args.chat_link and not args.chat_link.startswith("https://"):
        parser.error("The link to the chat has to use HTTPS")

    class Server(ThreadingHTTPServer):
        def verify_request(self, sock, client):
            sock.settimeout(5)
            return ipaddress.IPv4Address(client[0]) in network

    with Server((str(host), args.port), Handler) as server:
        server.authorities = {str(host), f"{host}:{server.server_port}"}
        if args.proxy_authority:
            server.authorities.add(args.proxy_authority.lower())
        server.chat_link = args.chat_link
        if args.chat:
            server.chat = chat.Chat(lambda: chat.transcripts(HERE.parents[1]), args.private)
            server.chat.start()
            server.usage = usage.Usage()
        ROOT.mkdir(mode=0o700, exist_ok=True)
        # Multiple listeners may serve the same preview producers.
        with (ROOT / "listeners.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_SH)
            (ROOT / "enabled").touch()
            try:
                server.serve_forever()
            finally:
                try:
                    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError:
                    pass
                else:
                    (ROOT / "enabled").unlink(missing_ok=True)


if __name__ == "__main__":
    main()
