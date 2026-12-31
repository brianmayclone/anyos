#!/usr/bin/env python3
"""Three things the owner can ask the managers for with one tap, and their reports.

The page sends the order to the leading manager. The manager answers with a report, which
the page shows under the button. A manager files it with

    tasks.py status < report.json

Fields: `text` (Markdown, required), `percent` (0 to 100), `parts`: a list of
{"name", "percent", "state": "done" | "work" | "stuck", "note"}.
"""
import json
import os
import sys
import time
from pathlib import Path

import answers

HOME = Path.home() / ".local/state/anyos-team/reports"
WAIT = 15 * 60  # after that a new order is possible although no report came
STATES = ("done", "work", "stuck")
FILE = ("Den Bericht auf Deutsch, einfach und ehrlich, mit „python3 scripts/vm-live/tasks.py {kind} < bericht.json“ im Ordner anyos ablegen "
        "(Felder: text als Markdown, percent, parts mit name, percent, state done/work/stuck, note). Er erscheint dann beim Knopf. Zusätzlich kurz antworten.")
ORDERS = dict(
    status="Auftrag „Aktueller Stand“: Fasse alles zusammen, was seit dem letzten Release passiert ist, wo wir stehen und wo es noch "
           "Themen gibt. Gib in Prozent an, wie weit das Vorhaben fürs nächste Release ist, insgesamt und je Teil, und wo es hängt. "
           "Prozente nur aus belegten Ergebnissen, nicht geschätzt klingen lassen, was geschätzt ist. " + FILE,
    stability="Auftrag „Stabilität einschätzen“: Gib eine technische Einschätzung, wie stabil der aktuelle Stand ist: Testergebnisse, "
              "Abstürze, Hänger, Datenverlust, bekannte Fehler nach Bereich (Kernel, Treiber, LXE, WXE, MXE, AXE, Oberfläche, Update) und "
              "was ungeprüft ist, vor allem auf echter Hardware. " + FILE,
    wake="Auftrag „Agenten wecken“: Sieh nach, welche Claude- und Codex-Sitzungen ruhen oder hängen, und bring sie mit ihrem nächsten "
         "offenen Punkt wieder an die Arbeit. Wer arbeitet, bleibt ungestört. Vorgaben des Nutzers zum Verbrauch gelten weiter. "
         "Danach in text kurz nennen, wer geweckt wurde und woran er arbeitet, und wer aus welchem Grund ruht. " + FILE)


def percent(value):
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not 0 <= value <= 100:
        raise ValueError("percent has to be a number from 0 to 100")
    return round(value)


def checked(report):
    """Only the known fields, with limits, so that the page can rely on them."""
    text = report.get("text")
    if not isinstance(text, str) or not text.strip():
        raise ValueError("text is missing")
    parts = []
    for part in report.get("parts") or []:
        if part.get("state") not in STATES or not str(part.get("name", "")).strip():
            raise ValueError("every part needs a name and a state: " + ", ".join(STATES))
        parts.append(dict(name=str(part["name"])[:80], state=part["state"], percent=percent(part.get("percent")),
                          note=str(part.get("note") or "")[:400]))
    return dict(text=text.strip()[:20000], percent=percent(report.get("percent")), parts=parts[:40])


class Tasks:
    def __init__(self, home=HOME):
        self.home = Path(home)

    def _read(self, name):
        try:
            return json.loads((self.home / name).read_text())
        except (OSError, ValueError):
            return None

    def _write(self, name, value):
        self.home.mkdir(mode=0o700, parents=True, exist_ok=True)
        fresh = self.home / f".{name}.{os.getpid()}"
        fresh.write_text(json.dumps(value, ensure_ascii=False))
        fresh.replace(self.home / name)

    def file(self, kind, report):
        if kind not in ORDERS:
            raise ValueError("unknown kind: " + str(kind))
        self._write(kind + ".json", dict(checked(report), at=time.time()))

    def state(self, clean=lambda text: text):
        """What was ordered and what came back, for the page."""
        found = {}
        for kind in ORDERS:
            order, report = self._read(kind + ".order") or {}, self._read(kind + ".json")
            at = order.get("at", 0)
            open_ = at > (report or {}).get("at", 0) and time.time() - at < WAIT
            if report:
                report = dict(report, text=clean(report["text"]),
                              parts=[dict(p, name=clean(p["name"]), note=clean(p["note"])) for p in report["parts"]])
            found[kind] = dict(since=at if open_ else None, to=order.get("to") if open_ else None, report=report)
        return found

    def place(self, kind, send):
        if kind not in ORDERS:
            raise ValueError(kind)
        if self.state()[kind]["since"]:
            raise answers.Refused("This is already on its way.")
        name = send(ORDERS[kind].format(kind=kind))
        self._write(kind + ".order", dict(at=time.time(), to=name))
        return name


if __name__ == "__main__":
    try:
        Tasks().file(sys.argv[1] if len(sys.argv) == 2 else None, json.load(sys.stdin))
    except (ValueError, AttributeError) as why:
        sys.exit(f"{why}\n{__doc__}")
    print("The page shows the report now.")
