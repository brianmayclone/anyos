# SPDX-License-Identifier: MIT
"""Exercise delayed and early WinMerge exits with the guest log reader."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from run import Guest
from windows_winmerge import launch


class LogGuest(Guest):
    def __init__(self, path):
        self.log = path
        self.offset = 0
        self.process = Mock()
        self.process.poll.return_value = None
        self.done = rb"lxe exit: tid=2 parent=1 code=0 "
        self.keys = []

    def wait(self, pattern, timeout=90):
        return super().wait(pattern, timeout=.2)

    def append(self, data):
        with self.log.open("ab") as stream:
            stream.write(data)

    def enter(self, command):
        self.append(self.before)

    def screenshot(self, name):
        pass

    def key(self, key):
        self.keys.append(key)
        self.append(self.after)


class WinMergeExit(unittest.TestCase):
    host = b"spawn: '/System/bin/wxeui' -> T3 (flat)\nfirst_present tid=3 win=4\n"
    crash = b"wxe run: process 4 exited with 139\nlxe exit: tid=2 parent=1 code=139 end\n"

    @patch("windows_winmerge.time.sleep")
    def test_delayed_exit_then_early_exit(self, sleep):
        with TemporaryDirectory() as work:
            guest = LogGuest(Path(work) / "guest.log")
            guest.before = self.host + b"EXCEPTION: waiting for close\n"
            guest.after = self.crash
            self.assertEqual(launch(guest, "folders-1", ""), 139)
            guest.before = self.crash
            self.assertEqual(launch(guest, "folders-2", ""), 139)
            self.assertEqual(guest.keys, ["alt-f4"])

    @patch("windows_winmerge.time.sleep")
    def test_different_shell_status(self, sleep):
        with TemporaryDirectory() as work:
            guest = LogGuest(Path(work) / "guest.log")
            guest.before = self.host
            guest.after = self.crash.replace(b"code=139", b"code=0")
            with self.assertRaisesRegex(RuntimeError, "did not end with 139"):
                launch(guest, "folders-1", "")


if __name__ == "__main__":
    unittest.main()
