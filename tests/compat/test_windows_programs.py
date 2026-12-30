"""Check the WXE browser test plan and GUI actions without starting a guest.

Synthetic result rows exercise both accounts independently of release progress.
"""
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, call, patch

import windows_programs as programs


class PlanTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.report = Path(directory.name) / "sample.md"

    def test_published_sample(self):
        self.assertEqual(list(programs.catalog()), list(range(1, 201)))
        programs.results()

    def test_catalog_rejects_bad_rank_source_duplicates_and_counts(self):
        sample = "".join(
            f"| {n:03} | App{n} | Vendor | https://example.org/{n} | 64 | MSI "
            f"| frei | pkg{n} | {201-n} |\n" for n in range(1, 201))
        self.report.write_text(sample)
        self.assertEqual(programs.catalog(self.report)[1], ("App1", "https://example.org/1"))
        for old, new in (("002", "003"), ("App2 ", "app1 "), ("pkg2 ", "PKG1 "),
                         ("https:", "http:"), ("199 |", "201 |"), ("200 |", "0 |")):
            with self.subTest(old=old):
                self.report.write_text(sample.replace(old, new, 1))
                with self.assertRaises(ValueError):
                    programs.catalog(self.report)
        self.report.write_text(sample.split("\n", 1)[1])
        with self.assertRaises(ValueError):
            programs.catalog(self.report)

    def test_results_require_evidence_and_prerequisites(self):
        row = "| R005 | root | Surf | 1.0 | ja | nein | ? | ? | ? | setup stopped |\n"
        for text in (row + row, row.replace("setup stopped", ""),
                     row.replace("R005", "R05"),
                     row.replace("005", "004").replace("Surf", "Firefox"),
                     row.replace("nein | ?", "nein | ja"),
                     row.replace("? | setup", "ja | setup"),
                     row.replace("ja | nein", "? | nein"), row.replace("005", "201")):
            with self.subTest(text=text):
                self.report.write_text(text)
                with self.assertRaises(ValueError):
                    programs.results(self.report)

    def test_milestone_separates_accounts_and_browser_samples(self):
        self.report.write_text(
            "| R005 | root | Surf | 1 | ja | ja | ja | nein | ja | task failed |\n"
            "| R005 | standard | Surf | 1 | nein | ? | ? | ? | ? | offline |\n"
            "| R005 | root | Firefox | 1 | ja | nein | ? | ? | ? | setup failed |\n"
            "| R025 | root | Surf | 1 | ja | ja | ja | ja | ja | saved |\n")
        output = StringIO()
        with redirect_stdout(output):
            programs.summary(programs.results(self.report), 20)
        report = output.getvalue()
        self.assertIn("1 of 20 distinct products attempted", report)
        self.assertIn("admin Surf 20 yes/no/unknown", report)
        self.assertIn("standard Surf 20 yes/no/unknown\ndownload 0 1 19", report)
        self.assertIn("standard Firefox 4 yes/no/unknown\ndownload 0 0 4", report)
        self.assertIn("root Surf 20 yes/no/unknown\ndownload 1 0 19\ninstall 1 0 19\n"
                      "start 1 0 19\ntask 0 1 19\nremove 1 0 19", report)
        self.assertIn("root Firefox 4 yes/no/unknown\ndownload 1 0 3\ninstall 0 1 3", report)


class GuiTests(unittest.TestCase):
    def setUp(self):
        self.guest = Mock()
        self.mouse = Mock()

    def send(self, line):
        programs.action(self.guest, self.mouse, line, "https://example.org/")

    def test_browser_and_finder(self):
        with patch.object(programs.time, "sleep"):
            self.send("site")
            self.send("double 1023 767")
            self.send("shot setup-1")
        self.assertEqual(self.guest.mock_calls, [
            call.key("ctrl-l"), call.enter("https://example.org/"), call.screenshot("setup-1")])
        self.mouse.assert_called_once_with((1023, 767), "left-down", "left-up",
                                           "left-down", "left-up")

    def test_invalid_actions_leave_guest_untouched(self):
        for line in ("click -1 0", "move 0 768", "double 1024 1", "shot ../test",
                     "site https://example.net", "wait 121", "key ret ret", "text x\ny"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                self.send(line)
        self.assertEqual(self.guest.mock_calls, [])
        self.mouse.assert_not_called()


if __name__ == "__main__":
    unittest.main()
