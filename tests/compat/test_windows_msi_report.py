# SPDX-License-Identifier: MIT
import unittest

from windows_msi_report import reports


class InstallerReportTests(unittest.TestCase):
    start = b"[1] wxe spawn: 'c:/Windows/SysWOW64/msiexec.exe' -> T10 (pe32, 12 pages)\n"
    first = b"[wxe-msi] action LaunchConditions failed: 1603\r\n"
    cost = b"[wxe-msi] action CostFinalize failed: 1620\n"
    exit = b"[4] lxe exit: tid=10 parent=9 code=1603 waiter=9\n"
    launcher = b"wxe run: process 10 exited with 1603\n"

    def test_action_and_process_status(self):
        for a, b in ((self.exit, self.launcher), (self.launcher, self.exit)):
            child = self.exit.replace(b"tid=10", b"tid=101")
            log = self.cost + self.start + child + self.first + self.cost + a + self.cost + b
            self.assertEqual(reports(log), [dict(tid=10, folder="syswow64", abi="pe32",
                first_failed_action="LaunchConditions", first_action_status=1603,
                cost_finalize_failures=[1620], exit=1603)])

    def test_two_engines(self):
        run = self.start + self.exit + self.launcher
        second = run.replace(b"10", b"20").replace(b"SysWOW64", b"system32").replace(b"pe32", b"pe32+")
        second = second.replace(b"1603", b"0")
        a, b = reports(run + second)
        self.assertIsNone(a["first_failed_action"])
        self.assertIsNone(a["first_action_status"])
        self.assertEqual((b["tid"], b["abi"], b["exit"]), (20, "pe32+", 0))
        with self.assertRaises(ValueError):
            reports(self.start + second + self.exit + self.launcher)

    def test_invalid_records(self):
        run = self.start + self.exit + self.launcher
        for trace in (b"", self.start.split(b" ->")[0] + run, run + self.launcher, run + self.exit, self.start + self.exit,
                      self.launcher + self.start + self.exit, run.replace(b"pe32", b"pe32+"),
                      self.start + self.launcher + self.exit.replace(b"1603", b"1620"),
                      self.start + self.cost[:-4] + run[len(self.start):]):
            with self.subTest(trace=trace), self.assertRaises(ValueError):
                reports(trace)
