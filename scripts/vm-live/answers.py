"""Answers of the owner to questions of the sessions, given on the page.

A reply is typed into the terminal of the session, exactly as if the owner had
done it there. The agents run on the same computer and must not be able to
approve their own requests by calling this server, so every reply needs the PIN
that the owner chose in the browser. Only a hash of it is kept.
"""
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import threading
import time

DAYS = 30  # until a browser has to sign in again
TRIES, PAUSE = 5, 900  # wrong PINs, then seconds of waiting
WORDS = {"yes": "Ja.", "no": "Nein."}


class Refused(Exception):
    """With the reason to show."""


class Lock:
    """The PIN and the browsers that are signed in."""

    def __init__(self, path):
        self.path = Path(path).expanduser()
        self.guard = threading.Lock()
        self.wrong = 0
        self.until = 0

    def _load(self):
        try:
            return json.loads(self.path.read_text())
        except FileNotFoundError:
            return {}

    def _save(self, data):
        part = self.path.with_suffix(".new")
        with os.fdopen(os.open(part, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as file:
            json.dump(data, file)
        part.replace(self.path)

    @staticmethod
    def _hash(pin, salt):
        return hashlib.scrypt(pin.encode(), salt=bytes.fromhex(salt), n=2 ** 15, r=8, p=1, maxmem=1 << 26).hex()

    @classmethod
    def _new(cls, pin, who):
        salt = secrets.token_hex(16)
        return dict(salt=salt, hash=cls._hash(pin, salt), who=who, browsers={})

    def set(self, pin):
        """For an owner who names the PIN before the first visit."""
        self._save(self._new(pin, None))

    def chosen(self):
        return "hash" in self._load()

    def owner(self, who):
        """Whether this visitor chose the PIN, or may still choose it."""
        data = self._load()
        return "hash" not in data or data.get("who") in (who, None)

    def sign_in(self, pin, who):
        """The first PIN is kept. Returns the token for this browser."""
        with self.guard:
            if time.time() < self.until:
                raise Refused(f"Too many wrong PINs. Try again in {int(self.until - time.time()) // 60 + 1} minutes.")
            data = self._load()
            if "hash" not in data:
                if not isinstance(pin, str) or not re.fullmatch(r"\d{4,12}", pin):
                    raise Refused("Choose 4 to 12 digits.")
                data = self._new(pin, who)
            elif data["who"] not in (who, None) or not isinstance(pin, str) or len(pin) > 12 \
                    or not hmac.compare_digest(self._hash(pin, data["salt"]), data["hash"]):
                self.wrong += 1
                if self.wrong >= TRIES:
                    self.wrong, self.until = 0, time.time() + PAUSE
                raise Refused("This is not the PIN.")
            self.wrong = 0
            data["who"] = who  # a PIN set beforehand belongs to its first user
            token = secrets.token_urlsafe(32)
            now = time.time()
            data["browsers"] = {k: end for k, end in data["browsers"].items() if end > now}
            data["browsers"][hashlib.sha256(token.encode()).hexdigest()] = now + DAYS * 86400
            self._save(data)
            return token

    def dismiss(self, question):
        with self.guard:
            data = self._load()
            data["gone"] = (data.get("gone", []) + [question])[-200:]
            self._save(data)

    def gone(self):
        return self._load().get("gone", [])

    def signed_in(self, token, who):
        data = self._load()
        key = hashlib.sha256((token or "").encode()).hexdigest()
        return bool(token) and data.get("who") == who and data.get("browsers", {}).get(key, 0) > time.time()


def terminals(path):
    """Transcript name to tmux session, from the list that starts the sessions."""
    found = {}
    for line in Path(path).expanduser().read_text().splitlines():
        parts = line.split("\t")
        if len(parts) >= 4 and not line.startswith("#"):
            found[parts[2]] = parts[0]
    return found


def one_line(text, most):
    """Without anything that a terminal could take for a key."""
    text = "".join(c if c.isprintable() else " " for c in text if c != "\r")
    text = re.sub(r"\s+", " ", text).strip()
    if len(text) > most:
        raise Refused(f"The text is too long. {most} characters fit.")
    return text


def reply(kind, text, question):
    """What is typed. It repeats the question, because others may have come since."""
    question = re.sub(r"\s+", " ", re.sub(r"[*`]", "", question)).strip()
    if len(question) > 300:
        question = "… " + question[-298:].partition(" ")[2]
    if kind == "text":
        text = one_line(text, 1000)
        if not text:
            raise Refused("Write an answer first.")
    elif kind in WORDS:
        text = WORDS[kind]
    else:
        raise Refused("Unknown answer.")
    return f"Antwort auf deine Rückfrage „{question}“: {text}"


def tmux(*args):
    done = subprocess.run(["tmux", *args], capture_output=True, text=True, timeout=5)
    if done.returncode:
        raise Refused("The terminal of this session was not found.")
    return done.stdout


def deliver(name, text, run=tmux, pause=time.sleep):
    """Type `text` into the empty input line of the session `name`."""
    place = f"={name}:"
    x, y, program = run("display-message", "-p", "-t", place, "#{cursor_x} #{cursor_y} #{pane_current_command}").split()
    if program != "claude":
        raise Refused("Claude does not run in this terminal at the moment.")
    lines = run("capture-pane", "-p", "-t", place).split("\n")
    row = int(y)
    line = lines[row] if row < len(lines) else ""
    if not line.startswith("❯") or row == 0 or not lines[row - 1].startswith("───"):
        raise Refused("The session shows a dialog. Please answer it in the Claude app.")
    # A suggestion in gray leaves the cursor at the start, typed text does not.
    if int(x) != 2 or row + 1 >= len(lines) or not lines[row + 1].startswith("───"):
        raise Refused("Somebody has begun to type in this session. Please answer in the Claude app.")
    # In pieces, because a large one would count as pasted.
    for at in range(0, len(text), 24):
        run("send-keys", "-t", place, "-l", "--", text[at:at + 24])
        pause(0.04)
    pause(0.4)
    run("send-keys", "-t", place, "Enter")


def the_team():
    import sys
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "team"))
    import team
    return team, team.Team()


def to_codex(thread, text):
    """Through the post of the team, whose service wakes the session"""
    _, post = the_team()
    name = next((name for name, member in post.codex().items() if member["thread"] == thread), None)
    if not name:
        raise Refused("This session does not belong to the team. Please answer in the ChatGPT app.")
    post.send("the page", name, text, owner=True)


def manager():
    """The name of the leading manager, and whether that is only the second one."""
    team, post = the_team()
    name = post.lead()
    return name, name != team.LEAD


def to_manager(terminal, text, type_in=deliver):
    """To the manager who leads. If its terminal takes no text, the second one gets it. Returns the name."""
    text = one_line(text, 3000)
    if not text:
        raise Refused("Write a message first.")
    text = f"Nachricht von der Agentenseite: {text}"  # never starts with a command of the terminal
    team, post = the_team()
    why = None
    if post.lead() == team.LEAD:
        try:
            type_in(terminal, text + " ")  # the space closes a suggestion for the last word
            return team.LEAD
        except Refused as problem:
            why = problem
    if team.SECOND not in post.codex():
        raise why or Refused("No manager can be reached at the moment.")
    post.send("the page", team.SECOND, text, owner=True)
    return team.SECOND
