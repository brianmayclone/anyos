"""How much of the Claude limits is used, as `claude -p /usage` tells it.

The command needs no conversation and costs nothing. This file never sees the
credentials. It runs only while somebody looks at the chat. The limits of Codex
come from its own service on this computer, which holds its sign-in.
"""
from datetime import datetime
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "team"))

EVERY = 300  # seconds
LINE = re.compile(r"^Current (session|week)(?: \(([^)]+)\))?: (\d+(?:\.\d+)?)% used(.*)$", re.M)


def read(text):
    """The limits in the output of /usage"""
    limits = []
    for kind, scope, used, rest in LINE.findall(text):
        reset = re.search(r"resets ([^(·]+)", rest)
        limits.append(dict(kind=kind, scope="" if scope in ("", "all models") else scope,
                           used=min(100, float(used)), resets=when(reset[1].strip()) if reset else None))
    return limits


def when(text):
    """Local time as seconds, or None if it is written in an unknown way"""
    now = datetime.now()
    for form in ("%b %d, %Y, %I%p", "%b %d, %Y, %I:%M%p", "%b %d, %I%p", "%b %d, %I:%M%p", "%I%p", "%I:%M%p"):
        try:
            # A date without a year needs one to be read on February 29.
            full = text if "%Y" in form or "%b" not in form else f"{now.year} {text}"
            time_ = datetime.strptime(full, form if full == text else "%Y " + form)
        except ValueError:
            continue
        if "%b" not in form:
            time_ = time_.replace(year=now.year, month=now.month, day=now.day)
            if time_ < now:
                return time_.timestamp() + 86400
        elif "%Y" not in form and (now - time_).days > 180:
            time_ = time_.replace(year=now.year + 1)
        return time_.timestamp()


def codex_limits(answer):
    """The limits in an answer to account/rateLimits/read"""
    limits = []
    for part in (answer["rateLimits"].get("primary"), answer["rateLimits"].get("secondary")):
        if part:
            long = (part.get("windowDurationMins") or 0) >= 7 * 1440
            limits.append(dict(kind="week" if long else "session", scope="", used=min(100, float(part["usedPercent"])),
                               resets=part.get("resetsAt")))
    return limits


def ask_codex():
    import codex  # scripts/team
    with codex.Service(timeout=15) as service:
        return codex_limits(service.call("account/rateLimits/read"))


class Usage:
    def __init__(self, codex=None):
        self.ask_codex, self.codex = codex, None
        self.limits, self.at = [], 0
        self.tried = 0
        self.lock = threading.Lock()

    def now(self):
        """The latest values. Older ones are renewed in the background."""
        with self.lock:
            if time.time() - self.tried > EVERY:
                self.tried = time.time()
                threading.Thread(target=self.renew, daemon=True).start()
        return dict(at=self.at, limits=self.limits, codex=self.codex) if self.limits or self.codex else None

    def renew(self):
        if self.ask_codex:
            try:
                self.codex = dict(at=time.time(), limits=self.ask_codex())
            except Exception as error:  # Codex may be absent, and the page works without it
                print("usage of Codex:", type(error).__name__, flush=True)
        program = shutil.which("claude") or str(Path.home() / ".local/bin/claude")
        try:
            with tempfile.TemporaryDirectory() as empty:
                done = subprocess.run([program, "-p", "/usage", "--safe-mode", "--output-format", "json",
                                       "--no-session-persistence"], cwd=empty, stdin=subprocess.DEVNULL,
                                      capture_output=True, text=True, timeout=60)
            limits = read(json.loads(done.stdout)["result"])
        except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
            print("usage:", type(error).__name__, flush=True)
            return
        if limits:
            self.limits, self.at = limits, time.time()
        else:
            print("usage: nothing in the answer", flush=True)
