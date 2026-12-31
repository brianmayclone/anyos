"""Offline checks for the optional second Claude account."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import unittest
from unittest.mock import patch

import usage


def reply(percent):
    data = dict(result=f"Current week (all models): {percent}% used", extra="private")
    return subprocess.CompletedProcess([], 0, json.dumps(data), "private")


class SecondAccount(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.enterContext(patch.object(usage, "CLAUDE2", self.folder))
        self.enterContext(patch.object(usage.shutil, "which", return_value="/mock/claude"))
        self.run_cli = self.enterContext(patch.object(usage.subprocess, "run"))
        self.state = usage.Usage()
        self.state.tried = time.time()  # Refresh synchronously in these tests.

    def snapshot(self):
        with patch.object(usage, "balance", return_value=None):
            return self.state.now()

    def test_missing_folder(self):
        with patch.object(usage, "CLAUDE2", self.folder / "absent"):
            self.state.renew_other("claude2", usage.CLAUDE2)
        self.run_cli.assert_not_called()
        self.assertIsNone(self.snapshot())

    def test_separate_commands(self):
        self.run_cli.side_effect = [reply(25), reply(0)]
        with patch.dict(os.environ, {"CLAUDE_CONFIG_DIR": str(self.folder), "SAMPLE": "private"}):
            self.state.renew()
            self.state.renew_other("claude2", usage.CLAUDE2)
        first, second = self.run_cli.call_args_list
        self.assertNotIn("CLAUDE_CONFIG_DIR", first.kwargs["env"])
        self.assertEqual(second.args[0], first.args[0])
        self.assertEqual(second.args[0][:3], ["/mock/claude", "-p", "/usage"])
        self.assertEqual(second.kwargs["env"]["CLAUDE_CONFIG_DIR"], str(self.folder))
        self.assertNotIn("private", second.kwargs["env"].values())
        data = self.snapshot()
        self.assertEqual(data["limits"][0]["used"], 25)
        self.assertEqual(data["claude2"]["limits"][0]["used"], 0)
        self.assertNotIn("private", json.dumps(data))

    def test_second_alone_and_sign_out(self):
        self.run_cli.return_value = reply(42)
        self.state.renew_other("claude2", usage.CLAUDE2)
        self.assertEqual(self.snapshot()["claude2"]["limits"][0]["used"], 42)
        self.state.codex = dict(at=1, limits=[dict(used=10)])
        for failure in (subprocess.CompletedProcess([], 1, reply(99).stdout),
                        subprocess.CompletedProcess([], 0, '{"result":"Please sign in"}'),
                        subprocess.CompletedProcess([], 0, '{"is_error":true,"result":"Current week: 1% used"}'),
                        subprocess.CompletedProcess([], 0, "private"),
                        subprocess.TimeoutExpired("private", 60)):
            self.run_cli.side_effect = [reply(42), failure]
            self.state.renew_other("claude2", usage.CLAUDE2)
            self.assertIsNotNone(self.state.claude2)
            with patch("builtins.print") as log:
                self.state.renew_other("claude2", usage.CLAUDE2)
            log.assert_not_called()
            self.assertIsNone(self.snapshot()["claude2"])
            self.assertEqual(self.snapshot()["codex"]["limits"][0]["used"], 10)

    def test_balance(self):
        plan = dict(version=1, goal="Goal", now="Now", steps=[dict(when="Now", do="Work")] * 4,
                    areas=[dict(team="claude2", area="Tools", note="Work", extra="private")])
        path = self.folder / "balance.json"
        path.write_text(json.dumps(plan))
        self.assertEqual(usage.balance(path)["areas"], [dict(team="claude2", area="Tools", note="Work")])


if __name__ == "__main__":
    unittest.main()
