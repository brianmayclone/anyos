# SPDX-License-Identifier: MIT
"""Check 7-Zip File Manager shutdown against synthetic guest logs."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from test_windows_winmerge import LogGuest
from windows_7zip_close import MANAGER, close_manager


class FileManagerExit(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        sleep = patch("windows_7zip_close.time.sleep")
        sleep.start()
        self.addCleanup(sleep.stop)
        self.guest = LogGuest(Path(work.name) / "guest.log")
        self.guest.before = (
            f"wxe spawn: '{MANAGER}' -> T4 (pe32+, x64)\n"
            "spawn: '/System/bin/wxeui' -> T3 (flat)\n"
            "first_present tid=3 win=5\n"
        ).encode()
        self.guest.after = (
            b"wxe run: process 4 exited with 0\n"
            b"lxe exit: tid=2 parent=1 code=0 end\n"
        )

    def test_close_and_reopen(self):
        close_manager(self.guest, "first")
        close_manager(self.guest, "reopen")
        self.assertEqual(self.guest.keys, ["alt-f4", "alt-f4"])

    def test_early_exit(self):
        self.guest.before += self.guest.after
        with self.assertRaisesRegex(RuntimeError, "ended before Alt\\+F4"):
            close_manager(self.guest, "early")
        self.assertEqual(self.guest.keys, [])

    def test_wrong_process(self):
        self.guest.after = self.guest.after.replace(b"process 4 ", b"process 40 ")
        with self.assertRaisesRegex(RuntimeError, "wrong process"):
            close_manager(self.guest, "other")

    def test_int3_despite_zero_exit(self):
        self.guest.after = b"EXCEPTION: Breakpoint (INT3) at RIP=0x1000 (TID=4)\n" + self.guest.after
        with self.assertRaisesRegex(RuntimeError, "guest diagnostic"):
            close_manager(self.guest, "breakpoint")

    def test_exit_133(self):
        self.guest.after = (
            b"wxe run: process 4 exited with 133\n"
            b"lxe exit: tid=2 parent=1 code=133 end\n"
        )
        with self.assertRaisesRegex(RuntimeError, "did not end with 0"):
            close_manager(self.guest, "failed")


if __name__ == "__main__":
    unittest.main()
