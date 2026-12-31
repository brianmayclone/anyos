"""What the Claude Code sessions of this project and the Codex sessions say and which pictures they look at.

Reads the transcripts that Claude Code writes and never changes them. Commands,
their output and what the user types are left out.
"""
import base64
import hashlib
import io
import json
from pathlib import Path
import re
import threading
import time

import codex_talk

FIRST = 64 << 20  # bytes at the end of a transcript to begin with
KEEP = 6000  # messages in memory
RECENT = 4 * 86400  # seconds after which a session no longer appears
WORKING = 90  # seconds without a new line after which a session counts as idle
RESTING = 7200  # seconds of silence after which it moves to the end of the list
# Said by the program, not by the agent
EMPTY = {"", "No response requested."}
SECRETS = re.compile(
    r"\b(?:gh[pousr]_\w{20,}|github_pat_\w{20,}|sk-[\w-]{20,}|xox[abprs]-[\w-]{10,}|AKIA[0-9A-Z]{16}"
    r"|eyJ[\w-]{10,}\.[\w-]{10,}\.[\w-]{5,}|tskey-[\w-]{10,})"
    r"|-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\Z)", re.S)


def private_words(files):
    """Values of the KEY=VALUE files with credentials for tests."""
    words = set()
    for path in files:
        try:
            lines = Path(path).expanduser().read_text().splitlines()
        except OSError:
            continue
        for line in lines:
            value = line.partition("=")[2].strip().strip("'\"")
            if len(value) >= 4 and not line.lstrip().startswith("#"):
                words.add(value)
    return sorted(words, key=len, reverse=True)


class Session:
    def __init__(self, path, name, team="claude"):
        self.path, self.name, self.team = path, name, team
        # Sessions of one place have the same card among the machines.
        self.place = codex_talk.thread(path) if team == "codex" else path.parent.name
        # Preserve existing links when a second profile has the same transcript name.
        identity = path.name
        if team in OTHERS:
            self.place = f"{team}/{self.place}"
            identity = f"{self.place}/{path.name}"
        self.id = hashlib.sha256(identity.encode()).hexdigest()[:10]
        self.offset = max(0, path.stat().st_size - FIRST)
        self.cut = self.offset > 0  # the first line is not complete
        self.last = 0
        self.said = ""  # beginning of the latest text
        self.titles = {}
        self.question = None  # the last one that the user has not answered

    def heard(self, text, when):
        self.last = when
        self.said = re.sub(r"[*`#|>]+|\s+", " ", text[:300]).strip()[:120]


def question_in(text):
    """The question at the end of a turn, which has a paragraph of its own."""
    last = re.split(r"\n\s*\n", text.strip())[-1].strip()
    return last if re.search(r"\?[*_)\"“”»]*$", last) and len(last) < 1500 else None


def typed(entry):
    """Whether the user wrote this, not the program or another session."""
    blocks = entry["message"]["content"]
    text = isinstance(blocks, str) or any(b.get("type") == "text" for b in blocks)
    kind = (entry.get("origin") or {}).get("kind")
    return text and entry.get("promptSource") != "system" and kind not in ("task-notification", "peer")


class Chat:
    def __init__(self, folders, credentials=(), codex=None):
        """`folders`: function that returns the transcript folders. `codex`: its folder."""
        self.folders, self.codex = folders, codex
        self.words = private_words(credentials)
        self.run = hashlib.sha256(str(time.time_ns()).encode()).hexdigest()[:8]
        self.lock = threading.Lock()
        self.sessions = {}
        self.messages = []
        self.pictures = {}
        self.next = 1
        self.small = {}
        self.ready = False

    def start(self):
        threading.Thread(target=self._follow, daemon=True).start()

    def _follow(self):
        turn = 0
        while True:
            try:
                self.update(look=turn % 10 == 0)
            except OSError as error:
                print("chat:", error, flush=True)
            turn += 1
            time.sleep(1)

    def update(self, look=True):
        if look:
            others = {projects(team): team for team in OTHERS}
            for folder in self.folders():
                team = others.get(folder.parent, "claude")
                for path in folder.glob("*.jsonl"):
                    if path not in self.sessions and not path.is_symlink() and time.time() - path.stat().st_mtime < RECENT:
                        self.sessions[path] = Session(path, folder.name, team)
            if self.codex:
                names = codex_talk.names(self.codex)
                for path in codex_talk.transcripts(self.codex):
                    if path not in self.sessions and not path.is_symlink() and time.time() - path.stat().st_mtime < RECENT:
                        self.sessions[path] = Session(path, "Codex", "codex")
                for path, session in self.sessions.items():
                    if session.team == "codex":
                        session.name = names.get(codex_talk.thread(path), session.name)
        new = []
        for path, session in list(self.sessions.items()):
            try:
                rows = self._read(session)
                for row in rows:
                    row["team"] = session.team  # retained messages outlive deleted transcripts
                new += rows
            except FileNotFoundError:
                del self.sessions[path]
        new.sort(key=lambda message: message["time"])
        with self.lock:
            for message in new:
                message["n"] = self.next
                self.next += 1
                self.messages.append(message)
            for old in self.messages[:-KEEP]:
                self.pictures.pop(old.get("picture"), None)
            del self.messages[:-KEEP]
            self.ready = True

    def _read(self, session):
        found = []
        size = session.path.stat().st_size
        if size < session.offset:
            session.offset = 0  # written anew
        if size == session.offset:
            return found
        with session.path.open("rb") as file:
            file.seek(session.offset)
            if session.cut:
                file.readline()
                session.cut = False
            while True:
                at = file.tell()
                line = file.readline()
                if not line.endswith(b"\n"):
                    session.offset = at  # not written to its end yet
                    return found
                if session.team == "codex":
                    if codex_talk.wanted(line):
                        try:
                            found += codex_talk.entry(self, session, at, json.loads(line), time_of, question_in)
                        except (ValueError, KeyError, TypeError, AttributeError):
                            pass
                    continue
                head = line[:4000]
                # Most lines are large and hold nothing for the chat.
                if b'"role":"assistant"' in head and b'"type":"api-request' not in head[:200] or \
                        b'"custom-title"' in head or b'"role":"user"' in head and (
                            b'"type":"image"' in line or b'"tool_use_id"' not in head):
                    try:
                        found += self._entry(session, at, json.loads(line))
                    except (ValueError, KeyError, TypeError, AttributeError):
                        continue

    def _entry(self, session, at, entry):
        kind = entry.get("type")
        if kind == "custom-title":
            session.name = entry.get("customTitle") or session.name
        if kind not in ("assistant", "user") or entry.get("isSidechain") or entry.get("isMeta"):
            return
        when = time_of(entry["timestamp"])
        blocks = entry["message"]["content"]
        if kind == "user" and typed(entry):
            session.question = None
        # A new session is listed before it has said anything.
        session.last = session.last or when
        if isinstance(blocks, str):
            return
        for block in blocks:
            base = dict(agent=session.id, time=when)
            if kind == "assistant" and block["type"] == "text":
                text = block["text"].strip()
                if text not in EMPTY:
                    text = self.clean(text)
                    session.heard(text, when)
                    if entry["message"].get("stop_reason") == "end_turn" and (asked := question_in(text)):
                        key = hashlib.sha256(f"{session.id}/{entry['uuid']}".encode()).hexdigest()[:20]
                        session.question = dict(id=key, agent=session.id, time=when, text=asked)
                    yield dict(base, text=text)
            elif kind == "assistant" and block["type"] == "tool_use":
                if len(session.titles) > 200:
                    session.titles.clear()
                session.titles[block["id"]] = str(block["input"].get("description") or "")
            elif kind == "user" and block["type"] == "tool_result" and isinstance(block.get("content"), list):
                for number, part in enumerate(block["content"]):
                    if part.get("type") != "image" or part["source"].get("type") != "base64":
                        continue
                    identity = f"{entry['uuid']}/{block['tool_use_id']}/{number}"
                    if session.team in OTHERS:
                        identity = f"{session.id}/{identity}"
                    key = hashlib.sha256(identity.encode()).hexdigest()[:20]
                    shown = self.shows(key, session, at, block["tool_use_id"], number, part["source"]["data"], when,
                                       self.clean(session.titles.get(block["tool_use_id"], "")))
                    if shown:
                        yield shown

    def shows(self, key, session, at, tool, number, data, when, title):
        """The message for a picture, or None if it is not one"""
        size = size_of(data)
        if not size:
            return None
        with self.lock:
            self.pictures[key] = (session.path, at, tool, number, session.team)
        session.last = when
        return dict(agent=session.id, time=when, picture=key, width=size[0], height=size[1], title=title)

    def clean(self, text):
        for word in self.words:
            text = text.replace(word, "•••")
        return SECRETS.sub("•••", text)

    def page(self, after=None, before=None, agent=None, limit=60):
        now = time.time()
        with self.lock:
            chosen = [m for m in self.messages if not agent or m["agent"] == agent]
            if after is not None:
                part = [m for m in chosen if m["n"] > after]
                more = False
            else:
                chosen = [m for m in chosen if before is None or m["n"] < before]
                part, more = chosen[-limit:], len(chosen) > limit
            latest = self.next - 1
        agents = []
        for session in list(self.sessions.values()):
            if session.last:
                try:
                    changed = session.path.stat().st_mtime
                except OSError:
                    continue
                agents.append(dict(id=session.id, name=self.clean(session.name), team=session.team, last=session.last, said=session.said,
                                   working=now - changed < WORKING))
        # Those who lead the others come first, then everybody who is busy these hours.
        agents.sort(key=lambda a: (not re.search(r"\b(?:master|manager)$", a["name"], re.I),
                                   now - a["last"] > RESTING, a["name"].lower()))
        return dict(run=self.run, ready=self.ready, latest=latest, more=more, agents=agents, messages=part)

    def looked_at(self):
        """The time and the name of the last picture of each session"""
        with self.lock:
            return {m["agent"]: (m["time"], m["picture"]) for m in self.messages if m.get("picture")}

    def questions(self):
        found = [s.question for s in list(self.sessions.values()) if s.question]
        return sorted(found, key=lambda q: q["time"])

    def asked(self, key):
        """(session, question) that is still open, or None"""
        for session in list(self.sessions.values()):
            question = session.question
            if question and question["id"] == key:
                return session, question

    def picture(self, key, small=False):
        """(bytes, content type) or None"""
        with self.lock:
            place = self.pictures.get(key)
            if small and key in self.small:
                return self.small[key], "image/jpeg"
        if not place:
            return None
        path, at, tool, number, team = place
        try:
            with path.open("rb") as file:
                file.seek(at)
                entry = json.loads(file.readline())
            if team == "codex":
                data, kind = codex_talk.picture(entry, number)
            else:
                block = next(b for b in entry["message"]["content"] if b.get("tool_use_id") == tool)
                source = block["content"][number]["source"]
                data, kind = source["data"], source.get("media_type")
            data = base64.b64decode(data)
        except (OSError, ValueError, KeyError, IndexError, StopIteration):
            return None
        if kind not in ("image/png", "image/jpeg", "image/webp", "image/gif"):
            return None
        if small:
            from PIL import Image
            image = Image.open(io.BytesIO(data)).convert("RGB")
            image.thumbnail((900, 900))
            out = io.BytesIO()
            image.save(out, "JPEG", quality=80)
            data, kind = out.getvalue(), "image/jpeg"
            with self.lock:
                if len(self.small) >= 200:
                    del self.small[next(iter(self.small))]
                self.small[key] = data
        return data, kind


def time_of(stamp):
    from datetime import datetime
    return round(datetime.fromisoformat(stamp).timestamp(), 3)


def size_of(data):
    from PIL import Image
    try:
        return Image.open(io.BytesIO(base64.b64decode(data))).size
    except (OSError, ValueError):
        return None


# Further Claude accounts and their folders
OTHERS = dict(claude2="claude-zwei", claude3="claude-drei")


def projects(team):
    return Path.home() / "Development" / OTHERS[team] / "projects"


def transcripts(project):
    """The checkout and adjacent worktrees in both Claude profiles."""
    name = re.sub(r"[^A-Za-z0-9]", "-", str(project))
    roots = (Path.home() / ".claude/projects", *map(projects, OTHERS))
    return [folder for root in roots for folder in (root / name, *root.glob(name + "-*"))
            if not folder.is_symlink() and folder.is_dir()]
