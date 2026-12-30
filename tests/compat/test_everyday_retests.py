"""Check retest scope and independent installation and launch results."""
import unittest

from everyday_80 import REPORT, parse_report
from everyday_retests import HEADER, RETESTS, counts, parse_retests


class RetestTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.original = REPORT.read_text(encoding="utf-8")
        plan, first = parse_report(cls.original)
        lines = [HEADER, "| --- | --- | --- | --- | --- | --- |"]
        for code, (_, setup, launch, _) in first.items():
            if setup == "ja" and launch != "nein":
                continue
            install = "–" if setup == "ja" else "?"
            start = "?" if launch == "nein" else "–"
            lines.append(f"| {code} | {plan[code]} | 1 | {install} | {start} | Offen |")
        cls.sample = "\n".join(lines)

    def test_published_retests(self):
        results = parse_retests(RETESTS.read_text(encoding="utf-8"), self.original)
        self.assertEqual(len(results), 45)
        self.assertEqual({k: sum(v) for k, v in counts(results)}, {"install": 42, "start": 12})

    def test_overlap_counts_each_stage_once(self):
        text = self.sample.replace("| L01 | Geany | 1 | ? | ? | Offen |",
                                   "| L01 | Geany | 1 | nein | ja | Text sichtbar |")
        results = parse_retests(text, self.original)
        self.assertEqual(dict(counts(results)), {"install": (0, 1, 41), "start": (1, 0, 11)})

    def test_invalid_rows(self):
        row = "| L01 | Geany | 1 | ? | ? | Offen |"
        for replacement in ("", row + "\n" + row, row.replace("L01", "L02"),
                            row.replace("Geany", "Editor"), row.replace("| 1 |", "|  |"),
                            row.replace("Offen", ""), row.replace("?", "–"),
                            row.replace("?", "maybe"), row.replace("L01 | Geany", "A01 | OpenCalc")):
            with self.subTest(replacement=replacement), self.assertRaises(ValueError):
                parse_retests(self.sample.replace(row, replacement), self.original)

    def test_inapplicable_is_not_unchecked(self):
        for stage in ("? | –", "– | ?"):
            text = self.sample.replace(stage, "? | ?", 1)
            with self.subTest(stage=stage), self.assertRaises(ValueError):
                parse_retests(text, self.original)


if __name__ == "__main__":
    unittest.main()
