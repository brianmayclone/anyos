#!/usr/bin/env python3
"""A relay for tests on this computer. It behaves like the part of a Firebase
Realtime Database that Remote Driver Assistance uses: PUT, PATCH, DELETE and
GET with server-sent events, and the access rules of the design.

The desk names itself with ?auth=SECRET. Everybody else reaches only what is
below an open place whose name they know. Listens on 127.0.0.1 only.
"""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import queue
import re
import threading
import time
from urllib.parse import parse_qs, urlsplit

TEXT = 256 << 10
WAITING = 64
# Kind, place, direction, run, piece.
GUEST = re.compile(r"/(places/[0-9]{4}|links/[0-9a-f]{32})/(up|down)/([0-9a-f]{16})(/p[0-9]{8})?")
WHOLE = re.compile(r"/(places/[0-9]{4}|links/[0-9a-f]{32})(/run)?")


class Store:
    def __init__(self):
        self.root, self.lock, self.listeners = {}, threading.Lock(), []
        self.sent = self.received = 0

    def at(self, path):
        node = self.root
        for name in path.strip("/").split("/"):
            node = node.get(name) if isinstance(node, dict) else None
        return node

    def put(self, path, value):
        names = path.strip("/").split("/")
        if value is None:
            self.remove(self.root, names)
        else:
            node = self.root
            for name in names[:-1]:
                node = node.setdefault(name, {})
            node[names[-1]] = value
        for base, events in self.listeners:
            if path == base or path.startswith(base + "/"):
                events.put(("put", {"path": path[len(base):] or "/", "data": value}))
            elif base.startswith(path + "/"):
                events.put(("put", {"path": "/", "data": self.at(base)}))

    def remove(self, node, names):
        """The database keeps no empty objects."""
        child = node.get(names[0]) if isinstance(node, dict) else None
        if child is None:
            return
        if len(names) > 1:
            self.remove(child, names[1:])
        if len(names) == 1 or child == {}:
            del node[names[0]]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def reply(self, code, value=None):
        body = b"" if code == 204 else json.dumps(value).encode()
        self.send_response(code)
        if code != 204:
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        self.server.store.sent += len(body)

    def target(self):
        parts = urlsplit(self.path)
        query = parse_qs(parts.query)
        if not parts.path.endswith(".json"):
            return None
        path = parts.path[:-5]
        if query.get("auth") == [self.server.secret]:
            return path if GUEST.fullmatch(path) or WHOLE.fullmatch(path) or re.fullmatch(r"/links/[0-9a-f]{32}/up", path) else None
        found = GUEST.fullmatch(path)
        whole = WHOLE.fullmatch(path)
        # The run of a place is the only other thing that may be read.
        if not found and not (whole and whole[2] and self.command == "GET"):
            return None
        base = self.server.store.at("/" + (found or whole)[1])
        run = base.get("run") if isinstance(base, dict) else None
        return path if run and run["until"] > time.time() * 1000 else None

    def body(self):
        size = int(self.headers.get("Content-Length", 0))
        if size > TEXT + 1024:
            self.close_connection = True
            return False, None
        data = self.rfile.read(size)
        self.server.store.received += size
        try:
            return True, json.loads(data)
        except ValueError:
            return False, None

    def fits(self, path, value):
        store, found = self.server.store, GUEST.fullmatch(path)
        if value is None or not found:
            return True
        if not found[4] or not isinstance(value, str) or len(value) > TEXT:
            return False
        waiting = store.at(path.rsplit("/", 1)[0])
        # What is there stays as it is until the receiver deletes it.
        return waiting is None or len(waiting) < WAITING and store.at(path) is None

    def change(self):
        good, value = (True, None) if self.command == "DELETE" else self.body()
        store = self.server.store
        with store.lock:
            path = self.target()
            if not path or not good or not self.fits(path, value):
                return self.reply(401, {"error": "Permission denied"})
            store.put(path, value)
        self.reply(204)

    do_PUT = do_DELETE = change

    def do_GET(self):
        store = self.server.store
        listens = self.headers.get("Accept") == "text/event-stream"
        events = queue.Queue()
        with store.lock:
            path = self.target()
            if not path:
                return self.reply(401, {"error": "Permission denied"})
            if not listens:
                return self.reply(200, store.at(path))
            events.put(("put", {"path": "/", "data": json.loads(json.dumps(store.at(path)))}))
            store.listeners.append((path, events))
        self.close_connection = True
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        try:
            while True:
                try:
                    name, data = events.get(timeout=self.server.alive)
                except queue.Empty:
                    name, data = "keep-alive", None
                out = f"event: {name}\ndata: {json.dumps(data, separators=(',', ':'))}\n\n".encode()
                self.wfile.write(out)
                store.sent += len(out)
        except OSError:
            pass
        finally:
            with store.lock:
                store.listeners.remove((path, events))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--secret", required=True, help="What the desk shows")
    parser.add_argument("--alive", type=float, default=30, help="Seconds between signs of life")
    args = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.daemon_threads = True
    server.store, server.secret, server.alive = Store(), args.secret, args.alive
    print(server.server_port, flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
