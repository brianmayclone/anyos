# SPDX-License-Identifier: MIT
"""Check PE32 serial output parsing without building or booting a guest."""
import unittest

from windows_noncontinuable32 import verify


class ResumeOutput(unittest.TestCase):
    marker = b"SEH32_RESUME pid=0000000008\r\n"
    status = b"wxe run: process 8 exited with %d\r\n" % 0xC0000025

    def test_one_attempt(self):
        verify(self.marker + self.status)

    def test_repeated_attempt(self):
        with self.assertRaises(RuntimeError):
            verify(self.marker * 2 + self.status)

    def test_two_processes(self):
        with self.assertRaises(RuntimeError):
            verify(self.marker + b"SEH32_RESUME pid=0000000009\r\n" + self.status)

    def test_missing_or_wrong_evidence(self):
        for output in (self.status, self.marker, self.status + self.marker,
                       self.marker + self.status.replace(b"process 8", b"process 9"),
                       self.marker + self.status * 2,
                       self.marker + b"wxe run: process 8 exited with 0",
                       self.marker + b"wxe run: process 8 exited with 37",
                       self.marker + b"WXE32: unhandled exception 0xc0000025"):
            with self.subTest(output=output), self.assertRaises(RuntimeError):
                verify(output)


if __name__ == "__main__":
    unittest.main()
