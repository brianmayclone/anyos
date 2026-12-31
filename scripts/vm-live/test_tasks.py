import tempfile
import time
import unittest
from unittest import mock

import answers
import tasks
from test_answers import Requests as Base

GOOD = dict(text="Gut.", percent=70.4, parts=[dict(name="WLAN", percent=30, state="stuck", note="fehlt")])


class Reports(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.tasks = tasks.Tasks(folder.name)

    def test_order_then_report(self):
        sent = []
        self.assertEqual(self.tasks.place("status", lambda text: sent.append(text) or "anyOS Master"), "anyOS Master")
        self.assertIn("tasks.py status <", sent[0])
        self.assertLess(len(sent[0]), 2900)  # a longer note would be cut
        self.assertEqual(self.tasks.state()["status"]["to"], "anyOS Master")
        with self.assertRaises(answers.Refused):
            self.tasks.place("status", sent.append)  # already on its way
        self.tasks.file("status", GOOD)
        state = self.tasks.state()["status"]
        self.assertIsNone(state["since"])
        self.assertEqual((state["report"]["percent"], state["report"]["parts"][0]["state"]), (70, "stuck"))
        self.tasks.place("status", lambda text: "x")

    def test_failed_order_is_not_open(self):
        def busy(_):
            raise answers.Refused("busy")
        with self.assertRaises(answers.Refused):
            self.tasks.place("wake", busy)
        self.assertIsNone(self.tasks.state()["wake"]["since"])

    def test_lost_order_can_be_repeated(self):
        self.tasks.place("wake", lambda _: "x")
        with mock.patch.object(time, "time", return_value=time.time() + tasks.WAIT + 1):
            self.assertIsNone(self.tasks.state()["wake"]["since"])

    def test_bad_reports(self):
        for change in (dict(text=" "), dict(percent=101), dict(percent=True), dict(percent="70"), dict(parts=[dict(name="x", state="red")])):
            with self.assertRaises(ValueError):
                self.tasks.file("status", {**GOOD, **change})
        for kind in ("../x", "other", None):
            with self.assertRaises(ValueError):
                self.tasks.file(kind, GOOD)

    def test_secrets_are_removed(self):
        self.tasks.file("status", dict(GOOD, text="geheim", parts=[dict(name="geheim", state="done", note="geheim")]))
        self.assertNotIn("geheim", str(self.tasks.state(lambda text: text.replace("geheim", "•"))))


class Requests(Base):
    def test_task_needs_the_pin(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.http.tasks, self.http.release_terminal = tasks.Tasks(folder.name), "claude-x"
        with mock.patch.object(answers, "to_manager", return_value="anyOS Master") as send:
            self.assertEqual(self.post("task", dict(kind="status"))[0], 409)
            send.assert_not_called()
            cookie = self.post("sign-in", dict(pin="246810"))[1]
            self.assertEqual(self.post("task", dict(kind="status"), cookie, Origin="https://elsewhere")[0], 403)
            self.assertEqual(self.post("task", dict(kind="rm"), cookie)[0], 400)
            self.assertEqual(self.post("task", dict(kind="status"), cookie)[0], 200)
            self.assertEqual(self.post("task", dict(kind="status"), cookie)[0], 409)
            self.assertEqual(send.call_count, 1)


if __name__ == "__main__":
    unittest.main()
