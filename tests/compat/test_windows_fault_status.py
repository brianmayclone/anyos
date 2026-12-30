# SPDX-License-Identifier: MIT
"""The native launcher must report the original NT status, including all high bits."""
import unittest

from windows_fault_status import verify


class FaultStatus(unittest.TestCase):
    start = b"wxe spawn: '/system/bin/faults64.exe' -> T173 (pe32+, 5 pages)\r\n"
    marker = b"faults passed\r\n"
    end = b"wxe run: process 173 exited with 3221225477\r\n"

    def test_both_abis(self):
        verify(64, self.start + self.marker + self.end)
        verify(32, self.start.replace(b"64", b"32").replace(b"pe32+", b"pe32") + self.marker + self.end)

    def test_native_signal_and_truncated_status_are_not_ntstatus(self):
        for status in (139, 5, 0, 0xc0000025):
            with self.subTest(status=status), self.assertRaisesRegex(RuntimeError, "STATUS_ACCESS_VIOLATION"):
                verify(64, self.start + self.marker + self.end.replace(b"3221225477", str(status).encode()))

    def test_unrelated_or_incomplete_runs(self):
        a, b, c = self.start, self.marker, self.end
        for data in (b+c, a+c, a+b, b+a+c, a+c+b, a+a+b+c, a+b+b+c, a+b+c+c,
                     a+b+c.replace(b"173", b"174"), a.replace(b"T173", b"T0")+b+c,
                     a.replace(b"pe32+", b"pe32")+b+c, a.replace(b"64.exe", b"32.exe")+b+c):
            with self.subTest(data=data), self.assertRaises(RuntimeError):
                verify(64, data)


if __name__ == "__main__":
    unittest.main()
