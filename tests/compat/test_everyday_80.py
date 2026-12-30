"""Validate the everyday desktop trial against its current Markdown report.

Mutations exercise individual errors while the number of attempts grows.
"""
from pathlib import Path
import re
import unittest

from everyday_80 import parse


REPORT = Path(__file__).resolve().parents[2] / "docs/everyday-80.md"


class EverydayTests(unittest.TestCase):
    def setUp(self):
        self.text = REPORT.read_text(encoding="utf-8")

    def invalid(self, old, new):
        self.assertIn(old, self.text)
        with self.assertRaises(ValueError):
            parse(self.text.replace(old, new, 1))

    def test_current_attempts(self):
        ids = re.findall(r"^\| \d+ \| ([RLAM]\d+) \|", self.text, re.MULTILINE)
        results = parse(self.text)
        self.assertCountEqual(results, ids)
        for marks in results.values():
            self.assertIsInstance(marks, tuple)
            self.assertEqual(len(marks), 4)
            self.assertLessEqual(set(marks), {"ja", "nein", "?"})

    def test_vlc_plays_after_failed_installation(self):
        self.assertEqual(parse(self.text)["L02"][1:], ("nein", "ja", "ja"))

    def test_duplicate_attempt(self):
        self.invalid("| 02 | R011 |", "| 02 | L01 |")

    def test_gap(self):
        self.invalid("| 02 | R011 |", "| 81 | R011 |")

    def test_swapped_plan_columns(self):
        self.invalid("| L01 Geany | A01 OpenCalc |", "| A01 OpenCalc | L01 Geany |")

    def test_wrong_name(self):
        self.invalid("| R011 7-Zip |", "| R011 Editor |")

    def test_duplicate_product(self):
        self.invalid("| L02 VLC |", "| L02 geany |")

    def test_empty_assessment(self):
        self.invalid("| ja | ja | ja | ja |", "| ? | ? | ? | ? |")

    def test_unknown_mark(self):
        self.invalid("| ja | ja | ja | ja |", "| maybe | ja | ja | ja |")

    def test_task_requires_start(self):
        for mark in ("nein", "?"):
            with self.subTest(start=mark):
                self.invalid("| ja | ja | ja | ja |", f"| ja | ja | {mark} | ja |")


if __name__ == "__main__":
    unittest.main()
