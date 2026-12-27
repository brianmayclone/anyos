#!/usr/bin/env python3
"""A relay for tests on this computer. It behaves like the part of Firebase
that Remote Driver Assistance uses: a Realtime Database (PUT, DELETE and GET
with server-sent events) that is closed for everybody without a token, and two
functions. `knock` passes on the pairing and gives a token once the desk has
granted it, `desk` gives one to who knows its secret.

Their tokens become passes for the database, which run out and can be renewed,
as at Google. Listens on 127.0.0.1 only.
"""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import queue
import re
import secrets
import threading
import time
from urllib.parse import parse_qs, urlsplit

TEXT = 256 << 10
WAITING = 64
RUN = r"[0-9a-f]{32}"
LINK = re.compile(rf"/links/({RUN})/(up|down)/({RUN})(/p[0-9]{{8}})?")
DESK = re.compile(rf"/(pair/[0-9]{{4}}|links/{RUN})(/run|/(up|down)(/{RUN}(/p[0-9]{{8}})?)?|/grant/{RUN})?")

class Store:
    def __init__(self):
        self.root, self.lock, self.listeners = {}, threading.Lock(), []
        self.sent = self.received = 0

    def at(self, path):
        node = self.root
        for name in path.strip("/").split("/"):
            node = node.get(name) if isinstance(node, dict) else None
        return node

    def open(self, base):
        run = self.at(base + "/run")
        return bool(run) and run["until"] > time.time() * 1000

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


class Server(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 64

    def token(self, claim):
        token = secrets.token_hex(16)
        self.tokens[token] = claim
        return token

    def give(self, claim):
        pass_ = secrets.token_hex(16)
        self.passes[pass_] = (claim, time.time() + self.life)
        return pass_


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
        """The path, if this token may do this here."""
        parts = urlsplit(self.path)
        token = parse_qs(parts.query).get("auth", [""])[0]
        path = parts.path[:-5]
        claim, end = self.server.passes.get(token, (None, 0))
        if time.time() > end:
            claim = None
        if not claim or not parts.path.endswith(".json"):
            return None
        if claim == "desk":
            return path if DESK.fullmatch(path) else None
        found = LINK.fullmatch(path)
        if not found or found[1] != claim or not self.server.store.open("/links/" + claim):
            return None
        way = {"PUT": "up", "GET": "down", "DELETE": "down"}[self.command]
        return path if found[2] == way and (found[4] or self.command == "GET") else None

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
        store = self.server.store
        if value is None or not re.search("/(up|down)/", path):
            return True
        if not re.search("/p[0-9]{8}$", path) or not isinstance(value, str) or len(value) > TEXT:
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

    def do_POST(self):
        good, value = self.body()
        value = value if good and isinstance(value, dict) else {}
        calls = {"/knock": self.knock, "/desk": self.desk, "/v1/token": self.renew,
                 "/v1/accounts:signInWithCustomToken": self.sign_in}
        call = calls.get(urlsplit(self.path).path, lambda _: None)
        answer = call(value)
        self.reply(200 if answer else 403, answer or {"error": "no"})

    def sign_in(self, value):
        claim = self.server.tokens.pop(value.get("token"), None)
        if claim:
            refresh = secrets.token_hex(16)
            self.server.refresh[refresh] = claim
            return {"idToken": self.server.give(claim), "refreshToken": refresh}

    def renew(self, value):
        claim = self.server.refresh.get(value.get("refresh_token"))
        if claim and value.get("grant_type") == "refresh_token":
            return {"id_token": self.server.give(claim), "refresh_token": value["refresh_token"]}

    def desk(self, value):
        if secrets.compare_digest(str(value.get("secret")), self.server.secret):
            return {"token": self.server.token("desk")}

    def knock(self, value):
        place, run, n, message = (value.get(k) for k in ("place", "run", "n", "message"))
        if not (isinstance(place, str) and re.fullmatch("[0-9]{4}", place) and isinstance(run, str) and re.fullmatch(RUN, run)
                and n in (1, 2) and isinstance(message, str) and re.fullmatch("[A-Za-z0-9_-]{1,1024}", message)):
            return None
        store, base = self.server.store, f"/pair/{place}"
        end = time.time() + self.server.wait
        with store.lock:
            path = f"{base}/up/{run}/p{n:08}"
            known = store.open(base) and store.at(path) is None
            if known:
                store.put(path, message)
        while time.time() < end:
            with store.lock:
                answer = known and store.at(f"{base}/down/{run}/p{n:08}")
                grant = known and store.at(f"{base}/grant/{run}")
            if answer and n == 1:
                return {"message": answer}
            if answer and grant:
                return {"message": answer, "token": self.server.token(grant["link"])}
            time.sleep(0.02)
        # The same answer and time, whatever was wrong.
        return None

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
    parser.add_argument("--secret", required=True, help="Of the desk")
    parser.add_argument("--alive", type=float, default=30, help="Seconds between signs of life")
    parser.add_argument("--wait", type=float, default=20, help="Longest time for an answer of the desk")
    parser.add_argument("--life", type=float, default=3600, help="Seconds until a pass runs out")
    args = parser.parse_args()
    server = Server(("127.0.0.1", args.port), Handler)
    server.tokens, server.refresh, server.passes = {}, {}, {}
    server.wait, server.life = args.wait, args.life
    server.store, server.secret, server.alive = Store(), args.secret, args.alive
    print(server.server_port, flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
