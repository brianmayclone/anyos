#!/usr/bin/env python3
"""What the list of tests on real hardware accepts, and how its page groups them"""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from hardware_tests import render, validate

EXAMPLE = {"id": "a", "device": "Card", "kind": "graphics", "bus": "pci", "hwid": "8086:1912", "driver": "d",
           "computer": "PC", "owner": "rented", "way": "passthrough", "date": "2026-12-28", "version": "0.5.1",
           "commit": "0" * 10, "results": {"start": "works", "3d": "fails"}, "notes": "Text.", "evidence": []}
LATER = EXAMPLE | {"id": "b", "version": "0.5.10", "results": {"3d": "works"}}


class Accepted(unittest.TestCase):
    def test_right(self):
        for change in ({}, {"kind": "input", "bus": "i2c", "hwid": "ELAN0672", "driver": "", "results": {"input": "no driver"}},
                       {"kind": "input", "bus": "usb", "hwid": "046D:C52B"}, {"kind": "input", "bus": "ps2", "hwid": ""},
                       {"kind": "computer", "bus": "", "hwid": "", "driver": "", "computer": "Notebook with a Core i5 of 2015",
                        "results": {"boot-usb": "works"}}):
            with self.subTest(change):
                validate([EXAMPLE | change], {"d": "hardware"})
        validate([EXAMPLE | {"way": "report", "commit": "", "results": {"3d": "fails"}}], {"d": "vm"})

    def test_wrong(self):
        for change in ({"results": {}}, {"results": {"3d": "maybe"}}, {"hwid": "1912"}, {"driver": "x"}, {"driver": ""},
                       {"results": {"3d": "no driver"}}, {"commit": ""}, {"version": ""}, {"date": ""},
                       {"notes": "Card 00:11:22:aa:bb:cc."}, {"notes": "By a.b@example.org."},
                       {"notes": "Serial number 5."}, {"notes": "At 192.0.2.1."}):
            with self.subTest(change), self.assertRaises(ValueError):
                validate([EXAMPLE | change], {"d": "hardware"})


class Page(unittest.TestCase):
    def test_newest_counts(self):
        page = render([EXAMPLE, LATER | {"version": "0.5.9", "id": "c"}, LATER])
        self.assertIn("| [Card](#b) | PC | ✓ | Handed to a VM | 2026-12-28 | 0.5.10 |", page)
        self.assertIn("Older tests: 2", page)

    def test_windows_driver_counts_separately(self):
        page = render([EXAMPLE, LATER | {"driver": "w"}], {"w"})
        self.assertIn("[Card](#a)", page)
        self.assertIn("[Card, with a Windows driver](#b)", page)
        self.assertNotIn("Older tests", page)


if __name__ == "__main__":
    unittest.main()
