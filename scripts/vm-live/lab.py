"""The Hardware Lab (docs/hardware-lab.md), seen through the page. The tool of the
lab is asked as a program of its own, so a fault there does not stop the page.
Nothing can be ordered here. Ending a rented computer needs the PIN (answers.py)."""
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

    def state(self):
        with self.lock:
            if time.monotonic() - self.asked > 2 or not self.asked:
                try:
                    found = json.loads(self._run("state", patience=6).stdout)
                    self.known = dict(found, running=True, guide=self.guide())
                except (OSError, ValueError, TypeError, subprocess.SubprocessError):
                    self.known = dict(running=False)
                self.asked = time.monotonic()
            return self.known

    def guide(self):
        """What the owner has to do next, written by the session of the lab"""
        try:
            return (self.home() / "guide.md").read_text()[:GUIDE]
        except (OSError, ValueError):
            return ""

    @staticmethod
    def home():
        return Path(os.environ.get("ANYOS_LAB_STATE", Path.home() / ".local/state/anyos-lab"))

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
