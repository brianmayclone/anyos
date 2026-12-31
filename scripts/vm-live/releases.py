#!/usr/bin/env python3
"""Releases that the owner orders on the page, with the time they should be ready.

An order is typed into the session that prepares the releases, like an answer
(answers.py). It is kept here until that session reports it as done:

    releases.py FILE            shows what is ordered
    releases.py FILE done KIND  removes it after the release is public
"""
from datetime import datetime
import json
from pathlib import Path
import re
import subprocess
import sys
import time

from answers import Refused, one_line

KINDS = {"testing": "Testing", "stable": "Stable"}
CYCLE = ("Extend", "Stabilize", "Optimize")
SOONEST, LATEST = 1800, 60 * 86400
DAYS = ("Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag")


def next_focus(text):
    """The step after the last Stable release, from the table in docs/releases.md."""
    rows = re.findall(r"^\|([^|]+)\|\s*(\w+)", text.partition("## Where we are")[2], re.M)
    rows = [(name.strip(), focus) for name, focus in rows if focus in CYCLE]
    for name, focus in rows:
        if name.lower().startswith("next"):
            return focus
    return CYCLE[(CYCLE.index(rows[-1][1]) + 1) % 3] if rows else CYCLE[0]


class Releases:
    def __init__(self, path, project=None):
        self.path, self.project = Path(path).expanduser(), project
        self.read, self.focus = 0, CYCLE[0]

    def orders(self):
        try:
            return json.loads(self.path.read_text())
        except FileNotFoundError:
            return {}

    def _save(self, orders):
        part = self.path.with_suffix(".new")
        part.write_text(json.dumps(orders))
        part.replace(self.path)

    def suggestion(self):
        if time.monotonic() - self.read > 300 or not self.read:
            self.read = time.monotonic()
            done = subprocess.run(["git", "-C", str(self.project), "show", "origin/main:docs/releases.md"],
                                  capture_output=True, text=True, timeout=10)
            if done.returncode == 0:
                self.focus = next_focus(done.stdout)
        return self.focus

    def state(self):
        return dict(orders=[dict(order, kind=kind) for kind, order in self.orders().items()], focus=self.suggestion())

    def place(self, data, send):
        """Checks the order, has it typed and keeps it only if that worked."""
        kind, until, focus = data.get("kind"), data.get("until"), data.get("focus")
        if kind not in KINDS:
            raise Refused("Choose Testing or Stable.")
        in_time(until)
        if kind == "stable" and focus not in CYCLE:
            raise Refused("Choose a focus.")
        orders = self.orders()
        if kind in orders:
            raise Refused(f"A {KINDS[kind]} release is already ordered. Withdraw it first.")
        note = one_line(str(data.get("note") or ""), 500)
        text = f"Release-Auftrag von der Agentenseite: Bitte bis {when(until)} ein neues {KINDS[kind]}-Release von anyOS auf GitHub veröffentlichen."
        if kind == "stable":
            text += f" Schwerpunkt: {focus}."
        if note:
            text += f" Hinweis: {note}"
        text += " Plane die Zeiten, gib den anderen Sitzungen den Redaktionsschluss durch und melde dich sofort, falls die Zeit nicht reicht."
        send(text)
        orders[kind] = dict(until=until, placed=time.time(), focus=focus if kind == "stable" else None, note=note)
        self._save(orders)

    def move(self, kind, until, send):
        """Only the time changes, everything else of the order stays."""
        orders = self.orders()
        if kind not in orders:
            raise Refused("This release is no longer ordered.")
        in_time(until)
        old = orders[kind]["until"]
        if abs(until - old) < 60:
            raise Refused("That is the time it already has.")
        send(f"Release-Auftrag verschoben: Das {KINDS[kind]}-Release soll nicht bis {when(old)}, sondern bis {when(until)} erscheinen. "
             "Alles andere am Auftrag bleibt. Plane die Zeiten neu, gib den anderen Sitzungen Bescheid und melde dich sofort, falls die Zeit nicht reicht.")
        orders[kind]["until"] = until
        self._save(orders)

    def withdraw(self, kind, send):
        orders = self.orders()
        if kind not in orders:
            raise Refused("This release is no longer ordered.")
        send(f"Release-Auftrag zurückgezogen: Das {KINDS[kind]}-Release bis {when(orders[kind]['until'])} soll nicht erscheinen. Sag den anderen Sitzungen Bescheid.")
        self.done(kind)

    def done(self, kind):
        orders = self.orders()
        orders.pop(kind, None)
        self._save(orders)


def in_time(until):
    if not isinstance(until, (int, float)) or not SOONEST <= until - time.time() <= LATEST:
        raise Refused("Choose a time at least half an hour from now.")


def when(stamp):
    day = datetime.fromtimestamp(stamp)
    return f"{DAYS[day.weekday()]}, {day:%d.%m.%Y, %H:%M} Uhr"


if __name__ == "__main__":
    if len(sys.argv) not in (2, 4) or len(sys.argv) == 4 and (sys.argv[2] != "done" or sys.argv[3] not in KINDS):
        sys.exit(__doc__)
    releases = Releases(sys.argv[1])
    if len(sys.argv) == 4:
        releases.done(sys.argv[3])
    for kind, order in releases.orders().items():
        print(KINDS[kind], when(order["until"]), order["focus"] or "", order["note"])
