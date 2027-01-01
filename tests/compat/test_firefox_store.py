# SPDX-License-Identifier: MIT
"""Require both Finder and LXE writes while typing during Inkscape unpack."""
from unittest import TestCase

from firefox_store import verify


UNPACK = b"[OK]\tUnpacking inkscape (1.2.2-2+b1) ...\n"
SETUP = b"[OK]\tSetting up inkscape (1.2.2-2+b1) ...\n"
EXIT = b"[41340] lxe exit: tid=42 parent=123 code=0 waiter=0\n"
FINDER = (b"[41002] [exfat-commit] path=/users/brian/received/payload/0/00/00.bin "
          b"size=131072 entry_dirty=true durable=true\n")
STORE = (b"[41006] [exfat-commit] path=/System/var/lxe/rootfs/usr/bin/inkscape.lxe-tmp "
         b"size=2048 entry_dirty=true durable=true\n")


class StoreOverlap(TestCase):
    def test_only_distinct_targets_inside_both_intervals(self):
        other = STORE.replace(b"bin/inkscape", b"share/inkscape/a.svg")
        outside = STORE.replace(b"inkscape", b"unrelated")
        prefix = outside + UNPACK + outside
        icon = STORE.replace(b"bin/inkscape", b"share/icons/org.inkscape.Inkscape.svg")
        middle = STORE + FINDER + outside + STORE + other + icon
        log = prefix + middle + outside + SETUP + outside + EXIT
        self.assertEqual(verify(log, len(prefix), len(prefix + middle), b"42"), 3)
        log = outside + UNPACK + FINDER + STORE + SETUP + outside + EXIT
        self.assertEqual(verify(log, 0, len(log), b"42"), 1)

    def test_neither_write_can_fall_outside_either_interval(self):
        for first, last in ((FINDER, STORE), (STORE, FINDER)):
            log = UNPACK + first + last + SETUP + EXIT
            for start, end in ((len(UNPACK + first), len(log)), (0, len(UNPACK + first)),
                               (len(UNPACK) + 10, len(log)), (0, len(UNPACK + first + last) - 5)):
                with self.subTest(first=first, start=start, end=end), self.assertRaises(RuntimeError):
                    verify(log, start, end, b"42")
            for bad in (first + UNPACK + last + SETUP, UNPACK + first + SETUP + last):
                with self.subTest(bad=bad), self.assertRaises(RuntimeError):
                    verify(bad + EXIT, 0, len(bad), b"42")

    def test_malformed_or_unrelated_writes(self):
        for old, new in ((b"/inkscape.", b"/unrelated."), (b"/usr/", b"/usr2/"), (b".lxe-tmp", b".lxe-tmp.bak"),
                         (b"size=2048", b"size=0"), (b"entry_dirty=true", b"entry_dirty=false"),
                         (b"durable=true", b"durable=false"), (b"durable=true", b"durable=truex"),
                         (b"/payload/", b"/payload2/"), (b"size=131072", b"size=1310720")):
            for first, last in ((FINDER, STORE), (STORE, FINDER)):
                if old not in first:
                    continue
                log = UNPACK + first.replace(old, new) + last + SETUP + EXIT
                with self.subTest(first=first, new=new), self.assertRaises(RuntimeError):
                    verify(log, 0, len(log), b"42")

    def test_exact_package_and_single_successful_exit_after_setup(self):
        body = UNPACK + FINDER + STORE + SETUP
        for log in (body, body + EXIT * 2, body + EXIT.replace(b"tid=42", b"tid=420"),
                    body + EXIT.replace(b"code=0", b"code=1"), UNPACK + FINDER + STORE + EXIT + SETUP,
                    body.replace(b"Unpacking inkscape ", b"Unpacking inkscape-data ") + EXIT,
                    body.replace(b"Setting up inkscape ", b"Setting up inkscape-data ") + EXIT):
            with self.subTest(log=log), self.assertRaises(RuntimeError):
                verify(log, 0, len(log), b"42")
