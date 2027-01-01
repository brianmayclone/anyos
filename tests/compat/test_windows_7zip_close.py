# SPDX-License-Identifier: MIT
"""Check 7-Zip installation and File Manager shutdown against synthetic guest logs."""
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from test_windows_winmerge import LogGuest
from windows_7zip_close import MANAGER, SETUP, close_manager, install


class InstallerExit(unittest.TestCase):
    launcher = b"spawn: '/System/bin/wxe' -> T2 (flat)\n"
    spawn = f"wxe spawn: '{SETUP}' -> T4 (pe32+, x64)\n".encode()
    kernel = b"lxe exit: tid=4 parent=2 code=0 waiter=2 children_killed=0\n"
    exit_ok = b"wxe run: process 4 exited with 0\n"

    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.guest = LogGuest(Path(work.name) / "guest.log")
        self.guest.history = 0
        self.guest.before = self.launcher + self.spawn + self.exit_ok + self.kernel + b"lxe exit: tid=2 parent=1 code=0 end\n"

    @patch("run.time.sleep")
    def test_setup(self, _sleep):
        install(self.guest)
        self.guest.before = self.launcher + self.spawn + self.kernel + self.exit_ok + b"lxe exit: tid=2 parent=1 code=0 end\n"
        install(self.guest)

    @patch("run.time.sleep")
    def test_invalid_setup(self, _sleep):
        cases = {
            "wrong path": self.spawn.replace(b"setup.exe", b"setupXexe") + self.exit_ok,
            "missing exit": self.spawn,
            "duplicate exit": self.spawn + self.exit_ok * 2,
            "conflicting exit": self.spawn + self.exit_ok + self.exit_ok.replace(b"with 0", b"with 1"),
            "ambiguous": self.spawn * 2 + self.exit_ok,
            "early exit": self.exit_ok + self.spawn,
            "other process": self.spawn + self.exit_ok.replace(b"process 4 ", b"process 40 "),
            "failed": self.spawn + self.exit_ok.replace(b"with 0", b"with 1"),
            "timeout": self.spawn + b"SPIN TIMEOUT\n" + self.exit_ok,
        }
        for name, block in cases.items():
            with self.subTest(name=name), self.assertRaises(RuntimeError):
                self.guest.before = self.launcher + block + self.kernel + b"lxe exit: tid=2 parent=1 code=0 end\n"
                install(self.guest)

    @patch("run.time.sleep")
    def test_kernel_exit(self, _sleep):
        cases = {
            "missing": b"",
            "failed": self.kernel.replace(b"code=0", b"code=1"),
            "wrong process": self.kernel.replace(b"tid=4 ", b"tid=40 "),
            "duplicate": self.kernel * 2,
        }
        for name, kernel in cases.items():
            with self.subTest(name=name), self.assertRaisesRegex(RuntimeError, "kernel exit"):
                self.guest.before = self.launcher + self.spawn + self.exit_ok + kernel + b"lxe exit: tid=2 parent=1 code=0 end\n"
                install(self.guest)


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
