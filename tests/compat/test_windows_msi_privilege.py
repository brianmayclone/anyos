# SPDX-License-Identifier: MIT
"""Check action host lifetimes across launcher and installer output."""
import unittest

from windows_msi_privilege import check_helpers


class HostLogTests(unittest.TestCase):
    host = b"[1] wxe spawn: '/tmp/Host.exe' -> T11 (pe32, 1 page)\n"
    exit_line = b"[2] lxe exit: tid=11 parent=10 code=0 waiter=0\n"
    launcher = b"wxe run: process 10 exited with 1602\n"
    installer = b"[3] lxe exit: tid=10 parent=9 code=1602 waiter=9\n"

    def test_either_parent_report_can_arrive_first(self):
        for reports in (self.launcher + self.installer, self.installer + self.launcher):
            check_helpers(self.host + self.exit_line + reports, b"10", 1)

    def test_conflicting_or_late_exit(self):
        failure = self.exit_line.replace(b"code=0", b"code=-1")
        for tail in (self.exit_line + failure + self.launcher + self.installer,
                     self.exit_line + self.launcher + self.installer + self.exit_line,
                     self.installer + self.exit_line + self.launcher,
                     self.launcher + self.exit_line + self.installer):
            with self.subTest(tail=tail), self.assertRaises(RuntimeError):
                check_helpers(self.host + tail, b"10", 1)


if __name__ == "__main__":
    unittest.main()
