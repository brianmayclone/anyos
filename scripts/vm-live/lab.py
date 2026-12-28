"""The Hardware Lab (docs/hardware-lab.md), seen through the page. The tool of the
lab is asked as a program of its own, so a fault there does not stop the page.
Nothing can be ordered here. Ending a rented computer and the access data need the PIN
(answers.py)."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import threading
import time

from answers import Refused

GUIDE = 20000


class Lab:
    def __init__(self, folder):
        self.tool = Path(folder).expanduser() / "lab.py"
        self.lock = threading.Lock()
        self.asked, self.known = 0, None

    def _run(self, *words, patience):
        return subprocess.run([sys.executable, "-B", self.tool, *words], capture_output=True, text=True,
                              timeout=patience, stdin=subprocess.DEVNULL)

    def access(self, data):
        """Hand the access data of the provider to the lab. They are neither kept nor
        repeated here, and only pass through a pipe that no other program sees."""
        words = {name: str(data.get(name, ""))[:200] for name in ("user", "password", "month")}
        try:
            done = subprocess.run([sys.executable, "-B", self.tool.with_name("access.py"), "--stdin"], text=True,
                                  input=json.dumps(words), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=60)
            answer = json.loads(done.stdout)
            good, text = answer["good"] is True, str(answer["text"])[:600]
        except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
            raise Refused("The tool of the lab did not answer. Please try again.") from None
        self.asked = 0
        if words["password"] and words["password"] in text:
            text = "Saved." if good else "That did not work."
        if not good:
            raise Refused(text)
        return text

    def state(self):
        with self.lock:
            if time.monotonic() - self.asked > 2 or not self.asked:
                try:
                    found = json.loads(self._run("state", patience=6).stdout)
                    self.known = dict(found, running=True, guide=self.guide(),
                                      access=(self.config() / "hetzner.json").is_file())
                except (OSError, ValueError, TypeError, subprocess.SubprocessError):
                    self.known = dict(running=False)
                self.asked = time.monotonic()
            return self.known

    def guide(self):
        """What the owner has to do next, written by the session of the lab"""
        try:
            text = (self.home() / "guide.md").read_text()[:GUIDE]
        except (OSError, ValueError):
            return ""
        try:
            return "" if self.seen().read_text() == self.mark(text) else text
        except (OSError, ValueError):
            return text

    def close(self, text):
        """Hide this guide on all devices, until the lab writes another one"""
        if not text or text != self.guide():
            raise Refused("The text has changed. Please read it again.")
        part = self.seen().with_suffix(".part")
        part.write_text(self.mark(text))
        part.replace(self.seen())
        self.asked = 0

    def seen(self):
        return self.home() / "guide.seen"

    @staticmethod
    def mark(text):
        return hashlib.sha256(text.encode()).hexdigest()

    @staticmethod
    def home():
        return Path(os.environ.get("ANYOS_LAB_STATE", Path.home() / ".local/state/anyos-lab"))

    @staticmethod
    def config():
        return Path(os.environ.get("ANYOS_LAB_CONFIG", Path.home() / ".config/anyos-lab"))

    def picture(self, run, number):
        path = self.home() / "runs" / run / f"{int(number)}.png"
        return None if path.is_symlink() or path.parent.is_symlink() else path.read_bytes()

    def end(self, name):
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,60}", str(name)):
            raise Refused("There is no such computer.")
        try:
            done = self._run("end", name, patience=60)
        except (OSError, subprocess.SubprocessError):
            done = None
        self.asked = 0
        if done is None or done.returncode:
            raise Refused("The provider did not confirm the end. Please end the computer at robot.hetzner.com.")
