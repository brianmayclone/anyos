# SPDX-License-Identifier: MIT
"""Receipt checks for the installation timer, without a guest."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import windows_install_speed as speed

STATUS = b"wxe run: process 24 exited with 0\n"
SYNC = b"\nreal\t1m4.075s\n"
ACTION = STATUS + SYNC


class Receipts(unittest.TestCase):
    def run_fixture(self, action=ACTION, sync=SYNC, remaining=None):
        folder = f"{speed.DRIVE}/{speed.NSIS[3:]}"
        with tempfile.TemporaryDirectory() as work:
            out = Path(work) / "results"
            args = ["measure", work, "--base", work, "--output", str(out), "--rounds", "1"]
            files = {f"/speed-0-{i}{suffix}.txt": data for i in range(len(speed.STEPS))
                     for suffix, data in [("", action), ("s", sync)]}
            with (patch("sys.argv", args), patch.object(speed, "overlay"),
                  patch.object(speed.shutil, "disk_usage") as usage,
                  patch.object(speed.subprocess, "Popen"), patch.object(speed, "read", return_value=files),
                  patch.object(speed, "entry_types", create=True, return_value={folder: remaining}),
                  patch("builtins.print")):
                usage.return_value.free = 8 << 30
                speed.main()
            return speed.json.loads((out / "times.json").read_text())

    def test_valid(self):
        results = self.run_fixture()
        self.assertEqual(len(results), 8)
        self.assertEqual(results["NSIS remove"], [64075])

    def test_failure_then_success(self):
        with self.assertRaises(RuntimeError):
            self.run_fixture(action=b"wxe run: process 23 exited with 1603\n" + ACTION)

    def test_invalid_action(self):
        for value in (STATUS + ACTION, SYNC, SYNC + STATUS, ACTION + SYNC,
                      ACTION.replace(b"24", b"0"), ACTION.replace(b"with 0", b"with 01"),
                      b"extra " + ACTION, ACTION.replace(b"4.075", b"60.075")):
            with self.subTest(value=value), self.assertRaises(RuntimeError):
                self.run_fixture(action=value)

    def test_invalid_sync(self):
        for value in (ACTION, SYNC + SYNC, b"", b"error" + SYNC):
            with self.subTest(value=value), self.assertRaises(RuntimeError):
                self.run_fixture(sync=value)

    def test_remaining_directory_or_file(self):
        for kind in ("directory", "file"):
            with self.subTest(kind=kind), self.assertRaises(RuntimeError):
                self.run_fixture(remaining=kind)


if __name__ == "__main__":
    unittest.main()
