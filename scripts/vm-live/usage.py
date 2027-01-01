"""How much of the Claude limits is used, as `claude -p /usage` tells it.

The command needs no conversation and costs nothing. This file never sees the
credentials. It runs only while somebody looks at the chat. The limits of Codex
come from its own service on this computer, which holds its sign-in.
"""
from datetime import datetime
import json
import os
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
CLAUDE2 = Path.home() / "Development/claude-zwei"
CLAUDE3 = Path.home() / "Development/claude-drei"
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


def ask_claude(config=None):
    # Keep both profiles independent of any account selected in the shell.
    env = {key: os.environ[key] for key in ("HOME", "PATH", "LANG", "LC_ALL", "TZ", "TMPDIR")
           if key in os.environ}
    if config is not None:
        if not config.is_dir():
            return []
        env["CLAUDE_CONFIG_DIR"] = str(config)
    program = shutil.which("claude") or str(Path.home() / ".local/bin/claude")
    with tempfile.TemporaryDirectory() as empty:
        done = subprocess.run([program, "-p", "/usage", "--safe-mode", "--output-format", "json",
                               "--no-session-persistence"], cwd=empty, env=env, stdin=subprocess.DEVNULL,
                              capture_output=True, text=True, timeout=60)
    if done.returncode:
        return []
    answer = json.loads(done.stdout)
    if not isinstance(answer, dict) or answer.get("is_error") or not isinstance(answer.get("result"), str):
        return []
    return read(answer["result"])


PLAN = Path.home() / ".local/state/anyos-team/balance.json"


def balance(path=PLAN):
    """Read only the display fields of a version 1 plan. Limits work without it."""
    def text(row, key):
        value = row[key]
        if not isinstance(value, str) or not value.strip() or len(value) > 1000:
            raise ValueError
        return value.strip()

    try:
        with path.open("rb") as stream:
            raw = stream.read(65537)
        if len(raw) > 65536:
            return None
        plan = json.loads(raw.decode("utf-8"))
        if type(plan["version"]) is not int or plan["version"] != 1:
            return None
        steps, areas = plan["steps"], plan["areas"]
        if not isinstance(steps, list) or len(steps) != 4 or not isinstance(areas, list) or len(areas) > 128:
            return None
        if any(row["team"] not in ("claude", "claude2", "claude3", "codex", "paused") for row in areas):
            return None
        return dict(goal=text(plan, "goal"), now=text(plan, "now"),
                    steps=[dict(when=text(row, "when"), do=text(row, "do")) for row in steps],
                    areas=[dict(team=row["team"], area=text(row, "area"), note=text(row, "note")) for row in areas])
    except (OSError, ValueError, TypeError, KeyError, RecursionError):
        return None


class Usage:
    def __init__(self, codex=None):
        self.ask_codex, self.codex = codex, None
        self.claude2 = self.claude3 = None
        self.limits, self.at = [], 0
        self.tried = 0
        self.lock = threading.Lock()

    def now(self):
        """The latest values. Older ones are renewed in the background."""
        with self.lock:
            if time.time() - self.tried > EVERY:
                self.tried = time.time()
                threading.Thread(target=self.renew, daemon=True).start()
                threading.Thread(target=self.renew_other, args=("claude2", CLAUDE2), daemon=True).start()
                threading.Thread(target=self.renew_other, args=("claude3", CLAUDE3), daemon=True).start()
        if self.limits or self.codex or self.claude2 or self.claude3:
            return dict(at=self.at, limits=self.limits, codex=self.codex, claude2=self.claude2,
                        claude3=self.claude3, balance=balance())

    def renew_other(self, name, config):
        try:
            limits = ask_claude(config)
        except (OSError, subprocess.SubprocessError, ValueError, TypeError, RecursionError):
            limits = []
        setattr(self, name, dict(at=time.time(), limits=limits) if limits else None)

    def renew(self):
        if self.ask_codex:
            try:
                self.codex = dict(at=time.time(), limits=self.ask_codex())
            except Exception as error:  # Codex may be absent, and the page works without it
                print("usage of Codex:", type(error).__name__, flush=True)
        try:
            limits = ask_claude()
        except (OSError, subprocess.SubprocessError, ValueError, KeyError, TypeError) as error:
            print("usage:", type(error).__name__, flush=True)
            return
        if limits:
            self.limits, self.at = limits, time.time()
        else:
            print("usage: nothing in the answer", flush=True)
