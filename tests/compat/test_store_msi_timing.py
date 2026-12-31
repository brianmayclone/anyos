"""Offline regression checks for the Store's x64 MSI timing boundaries."""

import unittest
from uuid import UUID

from store_msi_timing import measure


PRODUCT = UUID(int=1)
LOG = f"""[1] spawn: '/System/bin/wxe' -> T2 (flat)
[2] wxe spawn: '/Windows/System32/msiexec.exe' -> T3 (pe32+, 100 pages)
[9] wxe spawn: '/Windows/System32/msiexec.exe' -> T4 (pe32+, 100 pages)
[11] [exfat-commit] path=/app/MSI-{PRODUCT}/wxe-ownership.bin size=11 entry_dirty=true durable=true
[12] lxe exit: tid=4 parent=3 code=0 waiter=0
[12] lxe exit: tid=3 parent=2 code=0 waiter=2
[16] lxe exit: tid=2 parent=1 code=0 waiter=1
[18] [exfat-commit] path=/test/.msstore/stage-0123456789abcdef size=1022 entry_dirty=true durable=true
"""


class Timing(unittest.TestCase):
    def test_isolated_install(self):
        self.assertEqual(measure(LOG, 4, PRODUCT), (7, 3, 4, 2))

    def test_each_process_needs_one_successful_exit(self):
        for line in LOG.splitlines(keepends=True):
            if "lxe exit:" not in line:
                continue
            for status in ("1", "-1", "0"):
                extra = line.replace("code=0", "code=" + status)
                for replacement in (extra + line, line + extra, "", extra):
                    if replacement == line:
                        continue
                    with self.subTest(line=line, replacement=replacement):
                        with self.assertRaises(ValueError):
                            measure(LOG.replace(line, replacement), 4, PRODUCT)

    def test_other_engine_must_finish_before_wrapper(self):
        other = "[0] wxe spawn: '/Windows/SysWOW64/msiexec.exe' -> T5 (pe32, 90 pages)\n"
        for end in ("", "[10] lxe exit: tid=5 parent=1 code=1602 waiter=1\n"):
            with self.assertRaises(ValueError):
                measure(other + end + LOG, 4, PRODUCT)
        done = "[0] lxe exit: tid=5 parent=1 code=1602 waiter=1\n"
        self.assertEqual(measure(other + done + LOG, 4, PRODUCT), (7, 3, 4, 2))


if __name__ == "__main__":
    unittest.main()
