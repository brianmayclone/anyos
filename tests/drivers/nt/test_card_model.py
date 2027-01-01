# SPDX-License-Identifier: MIT
"""Host checks for the model's startup, live diagnostics and shutdown."""
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

import card_model


class ModelTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.log = Path(temp.name) / "model.log"

    def start(self, code):
        model = card_model.start([sys.executable, "-c", code], self.log)
        self.addCleanup(model.wait)
        self.addCleanup(model.kill)
        return model

    def test_live_output_larger_than_pipe(self):
        release = self.log.with_suffix(".stop")
        model = self.start(f"""
import os, sys, time
print('ready')
print('x' * (2 << 20))
print('progress', file=sys.stderr)
while not os.path.exists({str(release)!r}):
    time.sleep(.01)
print('done')
""")
        deadline = time.monotonic() + 5
        while not self.log.read_bytes().endswith(b"progress\n"):
            self.assertLess(time.monotonic(), deadline)
            time.sleep(.02)
        self.assertIsNone(model.poll())
        self.assertGreater(self.log.stat().st_size, 2 << 20)
        release.touch()
        self.assertIsNone(card_model.finish(model))
        self.assertTrue(self.log.read_bytes().endswith(b"done\n"))

    def test_unexpected_greeting(self):
        with self.assertRaises(RuntimeError):
            self.start("import time; print('failed'); time.sleep(30)")
        self.assertEqual(self.log.read_bytes(), b"failed\n")

    def test_early_exit(self):
        with self.assertRaises(RuntimeError):
            self.start("raise SystemExit(3)")

    def test_partial_greeting_times_out(self):
        with patch.object(card_model, "TIMEOUT", .2), self.assertRaises(subprocess.TimeoutExpired):
            self.start("import time; print('rea', end=''); time.sleep(30)")

    def test_shutdown_timeout_reaps(self):
        model = self.start("import time; print('ready'); time.sleep(30)")
        with patch.object(card_model, "TIMEOUT", .1), self.assertRaises(subprocess.TimeoutExpired):
            card_model.finish(model)
        self.assertIsNotNone(model.returncode)

    def test_failed_shutdown(self):
        release = self.log.with_suffix(".stop")
        model = self.start(f"""
import os, time
print('ready')
while not os.path.exists({str(release)!r}):
    time.sleep(.01)
raise SystemExit(4)
""")
        release.touch()
        with self.assertRaises(subprocess.CalledProcessError) as error:
            card_model.finish(model)
        self.assertEqual(error.exception.returncode, 4)


if __name__ == "__main__":
    unittest.main()
