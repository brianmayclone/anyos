"""Orders for releases and the desk of Remote Driver Assistance, without real ones."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import tempfile
import threading
import time
import unittest
from unittest import mock

import answers
import releases
import remote
from test_answers import Requests

TABLE = "## Where we are\n\n| Release | Focus |\n|---|---|\n| 0.5.1 | Extend |\n"


class Cycle(unittest.TestCase):
    def test_next_focus(self):
        self.assertEqual(releases.next_focus(TABLE), "Stabilize")
        self.assertEqual(releases.next_focus(TABLE + "| 0.5.2 (day) | Optimize |\n"), "Extend")
        self.assertEqual(releases.next_focus(TABLE + "| Next release | Optimize: speed |\n"), "Optimize")
        self.assertEqual(releases.next_focus(""), "Extend")

    def test_the_real_table(self):
        text = (Path(__file__).resolve().parents[2] / "docs" / "releases.md").read_text()
        self.assertIn("## Where we are", text)
        self.assertIn(releases.next_focus(text), releases.CYCLE)


class Orders(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.orders = releases.Releases(Path(folder.name) / "releases.json")
        self.sent = []

    def place(self, **change):
        order = dict(kind="stable", until=time.time() + 7200, focus="Stabilize", note="erst\nWLAN\x1b")
        self.orders.place({**order, **change}, self.sent.append)

    def test_order_and_withdraw(self):
        self.place()
        self.assertRegex(self.sent[0], r"bis \w+, \d\d\.\d\d\.\d{4}, \d\d:\d\d Uhr ein neues Stable-Release .*"
                                       r"Schwerpunkt: Stabilize\. Hinweis: erst WLAN Plane")
        self.assertEqual(list(self.orders.orders()), ["stable"])
        with self.assertRaisesRegex(answers.Refused, "already"):
            self.place()
        self.place(kind="testing", focus=None)
        self.assertNotIn("Schwerpunkt", self.sent[1])
        self.orders.withdraw("stable", self.sent.append)
        self.assertIn("zurückgezogen", self.sent[2])
        self.assertEqual(list(self.orders.orders()), ["testing"])
        with self.assertRaises(answers.Refused):
            self.orders.withdraw("stable", self.sent.append)

    def test_move(self):
        self.place()
        later = time.time() + 30000
        self.orders.move("stable", later, self.sent.append)
        self.assertRegex(self.sent[1], r"verschoben: Das Stable-Release soll nicht bis .* Uhr, sondern bis .* Uhr erscheinen")
        order = self.orders.orders()["stable"]
        self.assertEqual((order["until"], order["focus"], order["note"]), (later, "Stabilize", "erst WLAN"))
        for kind, until in (("testing", later), ("stable", later), ("stable", time.time()), ("stable", None)):
            with self.assertRaises(answers.Refused):
                self.orders.move(kind, until, self.sent.append)
        self.assertEqual(len(self.sent), 2)

    def test_refused(self):
        for change in (dict(kind="other"), dict(until=time.time()), dict(until="now"), dict(until=float("nan")),
                       dict(until=time.time() + 1e9), dict(focus="x"), dict(note="x" * 501)):
            with self.assertRaises(answers.Refused, msg=change):
                self.place(**change)
        self.assertFalse(self.sent)

    def test_not_kept_if_it_was_not_typed(self):
        def fail(_):
            raise answers.Refused("busy")
        with self.assertRaises(answers.Refused):
            self.orders.place(dict(kind="testing", until=time.time() + 7200), fail)
        self.assertEqual(self.orders.orders(), {})


class FakeDesk(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        visit = dict(id="a1", ticket="4827 1930 6652", note="Dell")
        self.send(dict(visits=[visit]))

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.got.append((self.path, self.headers["X-Assist-Page"], body))
        self.send(dict(error="full") if body.get("note") == "third" else {})

    def send(self, data):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(data).encode())


class Page(Requests):
    """Both need the PIN, like the answers."""

    def setUp(self):
        super().setUp()
        self.desk = HTTPServer(("127.0.0.1", 0), FakeDesk)
        self.desk.got = []
        threading.Thread(target=self.desk.serve_forever, daemon=True).start()
        self.addCleanup(self.desk.server_close)
        self.addCleanup(self.desk.shutdown)
        self.http.desk = remote.Desk(self.desk.server_port)
        self.http.releases = releases.Releases(Path(self.http.terminals).with_name("releases.json"), ".")
        self.http.release_terminal = "claude-main"

    def test_release(self):
        body = dict(kind="testing", until=time.time() + 7200)
        with mock.patch.object(answers, "deliver") as deliver:
            self.assertEqual(self.post("release", body)[0], 409)
            deliver.assert_not_called()
            cookie = self.post("sign-in", dict(pin="246810"))[1]
            self.assertEqual(self.post("release", body, cookie)[0], 200)
            self.assertEqual(deliver.call_args[0][0], "claude-main")
            move = dict(kind="testing", until=time.time() + 9000)
            self.assertEqual(self.post("release/move", move)[0], 409)
            self.assertEqual(self.post("release/move", move, cookie)[0], 200)
            self.assertEqual(self.http.releases.orders()["testing"]["until"], move["until"])
            self.assertEqual(self.post("release/withdraw", dict(kind="testing"), cookie)[0], 200)
        self.assertEqual(self.http.releases.orders(), {})

    def test_desk(self):
        ticket = dict(note="Dell", hours=8)
        self.assertEqual(self.post("remote/ticket", ticket)[0], 409)
        self.assertEqual(self.post("remote/end", dict(id="a1"))[0], 409)
        drivers = dict(id="a1", allowed=True)
        self.assertEqual(self.post("remote/drivers", drivers)[0], 409)
        self.assertEqual(self.desk.got, [])
        cookie = self.post("sign-in", dict(pin="246810"))[1]
        self.assertEqual(self.post("remote/ticket", ticket, cookie)[0], 200)
        self.assertEqual(self.post("remote/end", dict(id="a1"), cookie)[0], 200)
        self.assertEqual(self.desk.got, [("/api/ticket", "1", ticket), ("/api/end", "1", dict(id="a1"))])
        self.desk.got.clear()
        self.assertEqual(self.post("remote/drivers", drivers, cookie)[0], 200)
        self.assertEqual(self.post("remote/drivers", dict(id="a1", allowed="yes"), cookie)[0], 200)
        self.assertEqual(self.desk.got, [("/api/drivers", "1", drivers), ("/api/drivers", "1", dict(id="a1", allowed=False))])
        self.assertEqual(self.post("remote/ticket", dict(note="third", hours=8), cookie)[0], 409)

    def test_number_only_after_the_pin(self):
        self.assertIsNone(self.http.desk.state(False)["visits"][0]["ticket"])
        self.assertEqual(self.http.desk.state(True)["visits"][0]["ticket"], "4827 1930 6652")
        self.assertFalse(remote.Desk(1).state(True)["running"])


if __name__ == "__main__":
    unittest.main()
