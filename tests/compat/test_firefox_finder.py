# SPDX-License-Identifier: MIT
"""Check Finder copy evidence in a Firefox typing interval."""
from unittest import TestCase

from firefox_finder import verify_overlap


def commit(name):
    return (b"[31458] [exfat-commit] path=/users/brian/received/payload/" + name
            + b" size=131072 entry_dirty=true durable=true\r\n")


class FinderOverlap(TestCase):
    first = commit(b"0/00/00.bin")
    last = commit(b"3/31/31.bin")

    def test_only_distinct_targets_inside_window(self):
        outside = commit(b"1/07/09.bin")
        middle = self.first + self.first + self.last.replace(b"/users/brian", b"/Users/Brian")
        log = outside + middle + outside
        self.assertEqual(verify_overlap(log, len(outside), len(outside + middle)),
                         {"0/00/00.bin", "3/31/31.bin"})

    def test_duplicate_is_not_progress(self):
        for other in (b"", self.first, commit(b"0/00/00.BIN")):
            log = self.first + other
            with self.subTest(other=other), self.assertRaises(RuntimeError):
                verify_overlap(log, 0, len(log))

    def test_invalid_or_partial_interval(self):
        log = self.first + self.last
        for start, end in ((-1, len(log)), (0, len(log) + 1), (10, 10), (100, 5),
                           (log.index(b"path="), len(log)), (0, len(log) - 3)):
            with self.subTest(bounds=(start, end)), self.assertRaises(RuntimeError):
                verify_overlap(log, start, end)

    def test_wrong_target_or_incomplete_write(self):
        for old, new in ((b"/received/", b"/incoming/"), (b"/payload/", b"/payload2/"),
                         (b"3/31/31", b"4/31/31"), (b"3/31/31", b"3/32/31"),
                         (b"3/31/31", b"3/31/32"), (b"3/31/31", b"3/1/1"),
                         (b".bin", b".bin.bak"), (b"131072", b"1310720"),
                         (b"entry_dirty=true", b"entry_dirty=false"),
                         (b"durable=true", b"durable=false"), (b"durable=true", b"durable=truex")):
            log = self.first + self.last.replace(old, new)
            with self.subTest(replacement=new), self.assertRaises(RuntimeError):
                verify_overlap(log, 0, len(log))
