#!/usr/bin/env python3
"""Local viewer. Never connects to a VM monitor. The machines are only shown; with
--answers the owner can answer questions of the Claude Code sessions (answers.py)."""
import argparse
from http.cookies import CookieError, SimpleCookie
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import fcntl
import ipaddress
import json
from pathlib import Path
import re
import sys
import threading
import time
from urllib.parse import parse_qs

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "tests" / "compat"))
from vm_preview import runtime
import answers
import chat
import codex_talk
import releases
import lab
import remote
import resting
import tasks
import usage

ROOT = runtime()
ID = r"[0-9a-f]{20}"
OLD = 60  # seconds after which a picture is not shown any more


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


def fresh(item):
    """Old pictures are not shown. A desktop that just started has none yet."""
    return item["running"] if item["age"] is None else item["age"] < OLD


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
                if self.guest():
                    payload = payload.replace(b"<body", b'<body data-guest', 1)
            elif path in ("/chat.js", "/icons.js", "/awake.js", "/asks.js", "/release.js", "/remote.js", "/lab.js", "/talk.js", "/tasks.js", "/chat.css"):
                payload = (HERE / path[1:]).read_bytes()
                kind = ("text/javascript" if path.endswith("js") else "text/css") + "; charset=utf-8"
            elif path == "/api/chat":
                payload, kind = json.dumps(self.chat_page()).encode(), "application/json"
            elif path == "/api/managers":
                payload, kind = json.dumps(self.managers()).encode(), "application/json"
            elif path == "/api/tasks":
                payload, kind = json.dumps(self.tasks_page()).encode(), "application/json"
            elif path == "/api/remote":
                payload, kind = json.dumps(self.remote_page()).encode(), "application/json"
            elif path == "/api/lab":
                payload, kind = json.dumps(self.lab_page()).encode(), "application/json"
            elif match := re.fullmatch(r"/lab/picture/([0-9]{8}-[0-9]{6}-[0-9]{6})/([0-9]{1,3})", path):
                rooms = getattr(self.server, "lab", None)
                payload, kind = rooms and rooms.picture(*match.groups()), "image/png"
                if not payload:
                    return self.send_error(404)
                cache = "private, max-age=86400, immutable"
            elif match := re.fullmatch(r"/chat/picture/(" + ID + r")(/small)?", path):
                talk = getattr(self.server, "chat", None)
                found = talk and talk.picture(match[1], bool(match[2]))
                if not found:
                    return self.send_error(404)
                payload, kind = found
                cache = "private, max-age=86400, immutable"  # never changes
            elif path == "/api/vms":
                (ROOT / "watching").touch()
                items = cards()
                if rest := getattr(self.server, "resting", None):
                    rest.keep(items, ROOT)
                    items += rest.cards(items)
                items = [item for item in items if fresh(item)]
                payload, kind = json.dumps({"vms": items}).encode(), "application/json"
            elif match := re.fullmatch(r"/resting/(" + ID + r")", path):
                rest = getattr(self.server, "resting", None)
                found = rest and rest.picture(match[1])
                if not found:
                    return self.send_error(404)
                payload, kind = found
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
                    usage=self.server.usage.now() if hasattr(self.server, "usage") else None,
                    questions=[] if self.guest() else self.open_questions(), answers=self.may_answer(),
                    releases=self.server.releases.state() if hasattr(self.server, "releases") else None)

    def managers(self):
        """Who gets a message of the owner now."""
        if self.guest() or not hasattr(self.server, "releases"):
            return dict(available=False)
        name, away = answers.manager()
        return dict(available=True, name=name, away=away, answers=self.may_answer())

    def tasks_page(self):
        """The orders with one tap and the reports of the managers."""
        if self.guest() or not hasattr(self.server, "tasks"):
            return dict(available=False)
        return dict(available=True, answers=self.may_answer(), tasks=self.server.tasks.state(self.server.chat.clean))

    def remote_page(self):
        desk, may = getattr(self.server, "desk", None), self.may_answer()
        if not desk:
            return dict(available=False, link=getattr(self.server, "chat_link", None))
        return dict(desk.state(bool(may and may["signed"])), available=True, answers=may, local=self.server.desk_local)

    def lab_page(self):
        rooms = getattr(self.server, "lab", None)
        if not rooms:
            return dict(available=False, running=False, link=getattr(self.server, "chat_link", None))
        names = {session.id: session.name for session in list(self.server.chat.sessions.values())}
        waits = any("Hardware Lab" in names.get(q["agent"], "") for q in self.open_questions())
        return dict(rooms.state(), available=True, answers=self.may_answer(), question=waits)

    # ---- answers ----

    def open_questions(self):
        lock = getattr(self.server, "lock", None)
        gone = lock.gone() if lock else []
        return [q for q in self.server.chat.questions() if q["id"] not in gone]

    def may_answer(self):
        lock = getattr(self.server, "lock", None)
        if not lock or self.guest():
            return None
        who = self.visitor()
        return dict(chosen=lock.chosen(), signed=bool(who) and lock.signed_in(self.token(), who))

    def guest(self):
        """Somebody else with whom the owner shares this computer: may look, and nothing more."""
        lock = getattr(self.server, "lock", None)
        return bool(lock) and not lock.owner(self.visitor())

    def visitor(self):
        """Tailscale sets this for its own visitors and removes it from requests of others."""
        return self.headers.get("Tailscale-User-Login", "")[:200]

    def token(self):
        try:
            found = SimpleCookie(self.headers.get("Cookie", "")).get("__Host-answers")
        except CookieError:
            return None
        return found and found.value

    def do_POST(self):
        lock = getattr(self.server, "lock", None)
        hosts = self.headers.get_all("Host", [])
        size = self.headers.get("Content-Length", "")
        proxy = self.server.proxy
        if not lock or not proxy or [h.lower() for h in hosts] != [proxy] or not self.visitor() \
                or self.headers.get("Origin", "").lower() != "https://" + proxy \
                or self.headers.get("Content-Type") != "application/json" or not size.isdecimal() or int(size) > 16384 or self.guest():
            return self.send_error(403)
        cookie = text = None
        try:
            data = json.loads(self.rfile.read(int(size)))
            if self.path == "/api/sign-in":
                token = lock.sign_in(data.get("pin"), self.visitor())
                cookie = f"__Host-answers={token}; Max-Age={answers.DAYS * 86400}; Path=/; Secure; HttpOnly; SameSite=Strict"
            elif self.path in ("/api/answer", "/api/dismiss"):
                self.need_pin()
                self.answer(data, dismiss=self.path == "/api/dismiss")
            elif self.path == "/api/note" and hasattr(self.server, "releases"):
                self.need_pin()
                with self.server.answering:
                    text = answers.to_manager(self.server.release_terminal, str(data.get("text", "")))
            elif self.path == "/api/task" and hasattr(self.server, "tasks"):
                self.need_pin()
                with self.server.answering:
                    text = self.server.tasks.place(data.get("kind"), lambda order: answers.to_manager(self.server.release_terminal, order))
            elif self.path in ("/api/release", "/api/release/move", "/api/release/withdraw") and hasattr(self.server, "releases"):
                self.need_pin()
                send = lambda text: answers.deliver(self.server.release_terminal, text)
                with self.server.answering:
                    if self.path == "/api/release":
                        self.server.releases.place(data, send)
                    elif self.path == "/api/release/move":
                        self.server.releases.move(data.get("kind"), data.get("until"), send)
                    else:
                        self.server.releases.withdraw(data.get("kind"), send)
            elif self.path in ("/api/remote/ticket", "/api/remote/end", "/api/remote/drivers") and hasattr(self.server, "desk"):
                self.need_pin()
                self.server.desk.change(self.path.rpartition("/")[2], data)
            elif self.path == "/api/lab/end" and hasattr(self.server, "lab"):
                self.need_pin()
                self.server.lab.end(data.get("name"))
            elif self.path == "/api/lab/close" and hasattr(self.server, "lab"):
                self.server.lab.close(data.get("guide"))  # only hides a text, so no PIN
            elif self.path == "/api/lab/access" and hasattr(self.server, "lab"):
                self.need_pin()
                text = self.server.lab.access(data)
            else:
                return self.send_error(404)
            status, result = 200, dict(ok=True, text=text)
        except answers.Refused as why:
            status, result = 409, dict(ok=False, why=str(why))
        except (ValueError, AttributeError, TypeError):
            return self.send_error(400)
        payload = json.dumps(result).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Cache-Control", "no-store")
        if cookie:
            self.send_header("Set-Cookie", cookie)
        self.end_headers()
        self.wfile.write(payload)

    def need_pin(self):
        if not self.server.lock.signed_in(self.token(), self.visitor()):
            raise answers.Refused("Please enter the PIN again.")

    def answer(self, data, dismiss):
        with self.server.answering:
            found = self.server.chat.asked(data.get("question"))
            if not found:
                raise answers.Refused("This question is no longer open.")
            session, question = found
            if dismiss:
                self.server.lock.dismiss(question["id"])
            elif session.team == "codex":
                answers.to_codex(codex_talk.thread(session.path),
                                 answers.reply(data.get("answer"), str(data.get("text", "")), question["text"]))
            else:
                # The terminal list identifies a session by filename alone.
                if any(other.team != "codex" and other.path != session.path
                       and other.path.stem == session.path.stem
                       for other in list(self.server.chat.sessions.values())):
                    raise answers.Refused("More than one session has this ID. Please answer in the Claude app.")
                name = answers.terminals(self.server.terminals).get(session.path.stem)
                if not name:
                    raise answers.Refused("This session does not run in a terminal here. Please answer in the Claude app.")
                answers.deliver(name, answers.reply(data.get("answer"), str(data.get("text", "")), question["text"]))
            session.question = None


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
    parser.add_argument("--answers", metavar="FILE", help="Let the owner answer questions. Keeps the hash of the PIN in FILE")
    parser.add_argument("--terminals", metavar="FILE", help="List of the tmux sessions, for --answers")
    parser.add_argument("--releases", metavar="SESSION", help="tmux session that gets the orders for releases, for --answers")
    parser.add_argument("--desk", type=int, metavar="PORT", help="Port of Remote Driver Assistance here, for --answers")
    parser.add_argument("--desk-local", action="store_true", help="Say that the desk uses a relay for tests on this computer")
    parser.add_argument("--lab", metavar="DIR", help="scripts/lab, whose tool knows the rented test computers, for --answers")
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
    if args.answers and not (args.chat and args.proxy_authority and args.terminals):
        parser.error("Answers need --chat, --terminals and a proxy that knows its visitors")
    if (args.releases or args.desk or args.lab) and not args.answers:
        parser.error("Orders and visits need the PIN of --answers")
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
        server.proxy = (args.proxy_authority or "").lower()
        if args.answers:
            server.lock = answers.Lock(args.answers)
            server.terminals = args.terminals
            server.answering = threading.Lock()
            if args.releases:
                server.releases = releases.Releases(Path(args.answers).expanduser().with_name("releases.json"), HERE.parents[1])
                server.release_terminal = args.releases
                server.tasks = tasks.Tasks()
            if args.desk:
                server.desk = remote.Desk(args.desk)
                server.desk_local = args.desk_local
            if args.lab:
                server.lab = lab.Lab(args.lab)
        if args.chat:
            home = codex_talk.HOME if codex_talk.HOME.is_dir() else None
            server.chat = chat.Chat(lambda: chat.transcripts(HERE.parents[1]), args.private, home)
            server.chat.start()
            server.resting = resting.Resting(server.chat)
            server.usage = usage.Usage(usage.ask_codex if home else None)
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
