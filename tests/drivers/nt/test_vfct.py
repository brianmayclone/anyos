# SPDX-License-Identifier: MIT
"""python3 -m unittest discover -s tests/drivers/nt -p 'test_vfct.py'"""
import struct
import unittest

from vfct import ENTRY, entries, moved


def table(*cards):
    body = bytes(16) + struct.pack("<II", 76, 0) + bytes(16)
    for bus, number, bios in cards:
        body += ENTRY.pack(bus, 0, 0, 0x1002, number, 0, 0, 0, len(bios)) + bios
    return b"VFCT" + struct.pack("<IBB", 36 + len(body), 1, 0) + bytes(26) + body


class Vfct(unittest.TestCase):
    def test_only_the_place_changes(self):
        old = table((13, 0x13C0, b"\x55\xaa" * 50), (3, 0x744C, b"\x01" * 9))
        new = moved(old, (0x1002, 0x13C0), (1, 0, 0))
        self.assertEqual([e[1:] for e in entries(new)], [(1, 0, 0, 0x1002, 0x13C0, 100), (3, 0, 0, 0x1002, 0x744C, 9)])
        self.assertEqual(sum(new) % 256, 0)
        self.assertLessEqual({i for i, (a, b) in enumerate(zip(old, new)) if a != b}, {9, 76})

    def test_wrong_tables_are_refused(self):
        good = table((13, 0x13C0, b"\x55\xaa"))
        for bad in (good[:-1], b"SSDT" + good[4:], b""):
            self.assertRaises(ValueError, entries, bad)
        self.assertRaises(ValueError, moved, good, (0x1002, 0x744C), (1, 0, 0))


if __name__ == "__main__":
    unittest.main()
