# SPDX-License-Identifier: MIT
"""Replay WXE launcher records without booting a guest."""
import unittest

from windows_wxe_probes import verify_win64


class Win64Result(unittest.TestCase):
    path = "/System/var/wxe/drive_c/image64.exe"
    start = f"[38] wxe spawn: '{path}' -> T23 (pe32+, 20 pages)\r\n".encode()
    exit = b"wxe run: process 23 exited with 0\r\n"

    def test_matched_launch(self):
        self.assertEqual(verify_win64(self.path, self.start + b"other log\n" + self.exit), 23)

    def test_wrong_launch(self):
        for start in (b"", self.start * 2, self.start.replace(b"pe32+", b"pe32"),
                      self.start.replace(b".exe", b"xexe"), self.start.replace(b"T23", b"T230")):
            with self.subTest(start=start), self.assertRaises(RuntimeError):
                verify_win64(self.path, start + self.exit)

    def test_wrong_exit(self):
        for output in (self.start, self.exit + self.start, self.start + self.exit * 2,
                       self.start + self.exit.replace(b"with 0", b"with 15"),
                       self.start + self.exit.replace(b"23", b"230")):
            with self.subTest(output=output), self.assertRaises(RuntimeError):
                verify_win64(self.path, output)


if __name__ == "__main__":
    unittest.main()
