"""The desk of Remote Driver Assistance (docs/remote-driver-assistance.md), seen
through the page. The desk listens only on this computer and has no sign-in of
its own, so numbers of tickets and every change need the PIN (answers.py)."""
import json
from urllib.error import URLError
from urllib.request import ProxyHandler, Request, build_opener

from answers import Refused

ERRORS = {"full": "Two tickets are open already. End one of them first.", "hours": "This duration is not possible."}
LIMIT = 1 << 20


class Desk:
    def __init__(self, port):
        self.address = f"http://127.0.0.1:{port}"
        self.open = build_opener(ProxyHandler({})).open  # never through a proxy

    def _ask(self, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        with self.open(Request(self.address + path, data, {"X-Assist-Page": "1"}), timeout=4) as answer:
            return json.loads(answer.read(LIMIT))

    def state(self, signed):
        try:
            visits = self._ask("/api/state")["visits"]
        except (URLError, OSError, ValueError, KeyError):
            return dict(running=False, visits=[])
        if not signed:
            for visit in visits:
                visit["ticket"] = None
        return dict(running=True, visits=visits)

    def change(self, what, data):
        if what == "ticket":
            body = dict(note=str(data.get("note", ""))[:200], hours=int(data.get("hours", 0)))
        elif what == "drivers":
            body = dict(id=str(data.get("id", ""))[:40], allowed=data.get("allowed") is True)
        else:
            body = dict(id=str(data.get("id", ""))[:40])
        try:
            done = self._ask("/api/" + what, body)
        except (URLError, OSError, ValueError):
            raise Refused("The desk on the computer does not answer.") from None
        if done.get("error"):
            raise Refused(ERRORS.get(done["error"], "The desk refused this."))
