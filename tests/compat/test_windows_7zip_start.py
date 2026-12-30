# SPDX-License-Identifier: MIT
"""Receipt-time checks for one launch, independent of QEMU."""
import unittest

from windows_7zip_start import MANAGER, launch_ns


def launch_rows():
    return [
        b"[9] spawn: '/System/bin/wxe' -> T20 (flat, 10 pages)\r\n",
        f"[10] wxe spawn: '{MANAGER}' -> T22 (pe32+, 20 pages)\r\n".encode(),
        b"[11] spawn: '/System/bin/wxeui' -> T23 (flat, 3 pages)\r\n",
        b"compositor: first_present tid=23 win=8 size=632x449\n",
        b"[31] lxe exit: tid=23 parent=22 code=0 waiter=0 children_killed=0\r\n",
        b"wxe run: process 22 exited with 0\n",
        b"[32] lxe exit: tid=22 parent=20 code=0 waiter=20 children_killed=0\r\n",
        b"[33] lxe exit: tid=20 parent=1 code=0 waiter=0 children_killed=0\r\n",
    ]


class Startup(unittest.TestCase):
    def setUp(self):
        self.prefix = "älter\n".encode()
        self.rows = launch_rows()

    def read(self, together=False, *, rows=None):
        rows = self.rows if rows is None else rows
        data = self.prefix + b"".join(rows)
        begin = len(self.prefix)
        start = begin + len(rows[0])
        frame = begin + sum(map(len, rows[:4]))
        log = data + self.prefix
        samples = [(len(log), 200)] if together else [
            (start - 1, 1), (start, 10), (frame - 1, 80), (frame, 100), (len(log), 200)]
        return launch_ns(log, samples, begin, len(data))

    def test_complete_lines_in_original_bytes(self):
        self.assertEqual(self.read(), 90)

    def test_same_block_is_not_zero(self):
        with self.assertRaisesRegex(ValueError, "same read"):
            self.read(True)

    def test_wrong_chain_faults_and_truncated_exit(self):
        for index, old, new in [(3, b"tid=23", b"tid=230"), (3, b"632", b"1"),
                                (4, b"parent=22", b"parent=21"), (5, b"with 0", b"with 1"),
                                (6, b"parent=20", b"parent=2"), (7, b"\n", b"")]:
            rows = self.rows.copy()
            rows[index] = rows[index].replace(old, new)
            with self.subTest(index=index, old=old), self.assertRaises(ValueError):
                self.read(rows=rows)

    def test_ambiguous_frame_and_fault(self):
        for extra in [self.rows[3], b"SPIN TIMEOUT\n"]:
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                self.read(rows=self.rows[:4] + [extra] + self.rows[4:])

    def test_conflicting_record_before_success(self):
        for index, extra in [
            (3, b"compositor: first_present tid=23 win=7 size=320x449\n"),
            (5, b"wxe run: process 22 exited with 1\n"),
            (6, b"[31] lxe exit: tid=22 parent=20 code=1 waiter=20 children_killed=0\r\n"),
        ]:
            rows = self.rows.copy()
            rows.insert(index, extra)
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                self.read(rows=rows)

    def test_launcher_exit_before_status(self):
        rows = self.rows.copy()
        rows.insert(5, rows.pop(7))
        with self.assertRaises(ValueError):
            self.read(rows=rows)
