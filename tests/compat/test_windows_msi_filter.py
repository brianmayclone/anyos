# SPDX-License-Identifier: MIT
"""MSI worker accounting in a serial log containing a nested search."""
import unittest

from windows_msi_filter import measure


class WorkerLogTests(unittest.TestCase):
    launcher = b"[1] spawn: '/System/bin/wxe' -> T9 (flat)\n"
    start = b"[2] wxe spawn: 'c:/windows/system32/msiexec.exe' -> T10 (pe32+)\n"
    worker = b"[3] spawn: '/System/bin/wxe' -> T11 (flat)\n"
    search = b"[4] spawn: '/System/bin/wxe' -> T12 (flat)\n"
    search_exit = b"[5] lxe exit: tid=12 parent=10 code=0 waiter=0\n"
    worker_exit = b"[6] lxe exit: tid=11 parent=10 code=0 waiter=0\n"
    end = b"[7] lxe exit: tid=10 parent=9 code=1602 waiter=9\n"

    def test_nested_search(self):
        data = (self.launcher + self.start + self.worker + self.search +
                self.search_exit + self.worker_exit + self.end)
        self.assertEqual(measure(data, 1602, worker_count=2), (1, 5))
        with self.assertRaises(RuntimeError):
            measure(data, 1602)

    def test_exit_must_be_unique_and_within_worker_lifetime(self):
        data = self.start + self.worker + self.worker_exit + self.end
        self.assertEqual(measure(data, 1602), (1, 5))
        failed = self.worker_exit.replace(b"code=0", b"code=1")
        for replacement in (b"", failed, self.worker_exit * 2, self.worker_exit + failed,
                            self.worker_exit.replace(b"parent=10", b"parent=9"),
                            self.worker_exit.replace(b"[6]", b"[8]")):
            with self.subTest(replacement=replacement), self.assertRaises(RuntimeError):
                measure(data.replace(self.worker_exit, replacement), 1602)
        for trace in (self.start + self.worker_exit + self.worker + self.end,
                      self.start + self.worker + self.end + self.worker_exit):
            with self.assertRaises(RuntimeError):
                measure(trace, 1602)


if __name__ == "__main__":
    unittest.main()
