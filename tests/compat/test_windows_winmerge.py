# SPDX-License-Identifier: MIT
"""Exercise delayed and early WinMerge exits with the guest log reader."""
from contextlib import redirect_stdout
from io import StringIO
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
    spawn = b"wxe spawn: '/System/var/wxe/drive_c/wm/WinMergeU.exe' -> T4 (pe32+)\n"
    host = spawn + b"spawn: '/System/bin/wxeui' -> T3 (flat)\nfirst_present tid=3 win=4\n"
    crash = b"wxe run: process 4 exited with 139\nlxe exit: tid=2 parent=1 code=139 end\n"

    @patch("windows_winmerge.time.sleep")
    def test_delayed_exit_then_early_exit(self, sleep):
        with TemporaryDirectory() as work:
            guest = LogGuest(Path(work) / "guest.log")
            guest.before = self.host + b"EXCEPTION: waiting for close\n"
            guest.after = self.crash
            self.assertEqual(launch(guest, "folders-1", ""), 139)
            guest.before = self.spawn + self.crash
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

    @patch("windows_winmerge.time.sleep")
    def test_foreign_exit(self, sleep):
        with TemporaryDirectory() as work:
            guest = LogGuest(Path(work) / "guest.log")
            guest.before = self.spawn + self.crash.replace(b"process 4", b"process 40")
            with self.assertRaisesRegex(RuntimeError, "does not match WinMerge"):
                launch(guest, "folders-1", "")

    @patch("windows_winmerge.time.sleep")
    def test_first_matching_access_report(self, sleep):
        with TemporaryDirectory() as work:
            guest = LogGuest(Path(work) / "guest.log")
            fault = b"wxe exception: T4 0xc0000005 in winmergeu.exe at 0x1234, access 0 of 0x40\n"
            guest.before = (self.spawn + fault.replace(b"T4 ", b"T40 ").replace(b"1234", b"8888")
                            + fault.replace(b"winmergeu.exe", b"other.exe")
                            + fault + fault.replace(b"1234", b"9999") + self.crash)
            with redirect_stdout(StringIO()) as output:
                self.assertEqual(launch(guest, "folders-1", ""), 139)
            self.assertEqual(output.getvalue().splitlines(), [
                "folders-1 T4 exit 139",
                "folders-1 first WinMerge access report 0xc0000005 in winmergeu.exe "
                "at 0x1234, access 0 of 0x40",
            ])


if __name__ == "__main__":
    unittest.main()
