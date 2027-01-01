# SPDX-License-Identifier: MIT
"""Require distinct GIMP bundle writes while typing in Firefox."""
from unittest import TestCase

from firefox_gimp import verify, workload


CONFIRM = b"MXE_IMAGE_CONFIRM org.gimp.gimp\n"
SAVED = b"MXE_IMAGE_SAVED\n"


def commit(name):
    return (b"[41002] [exfat-commit] path=/Applications/.mxe-123/Contents/" + name
            + b" size=2048 entry_dirty=true durable=true\r\n")


FIRST = commit(b"MacOS/gimp")
LAST = commit(b"Resources/share/gimp/brushes/Soft brush.gbr")


class GimpOverlap(TestCase):
    def test_only_distinct_targets_inside_stream(self):
        prefix = CONFIRM + commit(b"Info.plist")
        middle = FIRST + FIRST + LAST
        log = prefix + middle + commit(b"Resources/gimp.icns") + SAVED
        self.assertEqual(verify(log, len(prefix), len(prefix + middle)), 2)

    def test_require_complete_writes_in_one_bundle(self):
        for other in (b"", FIRST, LAST.replace(b".mxe-123", b".mxe-124"),
                      LAST.replace(b".mxe-123", b".mxe-abc"), LAST.replace(b"Contents/", b"Contents2/"),
                      LAST.replace(b"/Applications/", b"/tmp/Applications/"),
                      LAST.replace(b"size=2048", b"size=0"), LAST.replace(b"entry_dirty=true", b"entry_dirty=false"),
                      LAST.replace(b"durable=true", b"durable=false"), LAST.replace(b"durable=true", b"durable=truex")):
            middle = FIRST + other
            with self.subTest(other=other), self.assertRaises(RuntimeError):
                verify(CONFIRM + middle + SAVED, len(CONFIRM), len(CONFIRM + middle))

    def test_single_pair_of_exact_markers(self):
        for before, after in ((b"", SAVED), (CONFIRM, b""), (CONFIRM * 2, SAVED),
                              (CONFIRM, SAVED * 2), (SAVED, CONFIRM),
                              (b"MXE_IMAGE_CONFIRM org.gimp.gimp2\n", SAVED),
                              (CONFIRM, b"MXE_IMAGE_SAVED_EXTRA\n")):
            body = before + FIRST + LAST
            with self.subTest(before=before, after=after), self.assertRaises(RuntimeError):
                verify(body + after, len(before), len(body))

    def test_stream_must_be_bracketed_and_contain_both_writes(self):
        start = len(CONFIRM)
        end = len(CONFIRM + FIRST + LAST)
        log = CONFIRM + FIRST + LAST + SAVED
        for a, b in ((0, end), (start, len(log)), (start + len(FIRST), end),
                     (start, end - 5), (start, start), (-1, end), (start, len(log) + 1)):
            with self.subTest(bounds=(a, b)), self.assertRaises(RuntimeError):
                verify(log, a, b)

    def test_require_inkscape_activity_even_if_setup_line_is_lost(self):
        prefix = CONFIRM + b"Unpacking inkscape (1.2.2)\n"
        write = commit(b"file").replace(b"/Applications/.mxe-123/Contents/file",
                                        b"/System/var/lxe/rootfs/usr/bin/inkscape.lxe-tmp")
        body = FIRST + write + LAST
        self.assertEqual(workload(prefix + body + SAVED, len(prefix), len(prefix + body)), (2, 1))
        second = write.replace(b"bin/inkscape.", b"bin/inkscape-extra.")
        nested = write + FIRST + LAST + second
        self.assertEqual(workload(prefix + nested + SAVED, len(prefix), len(prefix + nested)), (2, 2))
        for bad in (FIRST + LAST + write + second,
                    write + second + FIRST + LAST,
                    FIRST + LAST + write + FIRST,
                    write + FIRST + LAST + write,
                    body.replace(b"inkscape", b"unrelated"),
                    FIRST + b"Setting up inkscape (1)\n" + write + LAST,
                    FIRST + LAST + b"Setting up inkscape (1)\n" + write):
            with self.subTest(bad=bad), self.assertRaises(RuntimeError):
                workload(prefix + bad + SAVED, len(prefix), len(prefix + bad))
