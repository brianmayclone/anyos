"""Small host fixtures for Office copy sizing."""
from contextlib import redirect_stdout
import io
import json
import unittest

from windows_office_blocks import delays, report, sizes


def event(name, ms, thread="1"):
    path = "C:/Microsoft Office/"
    src = path + "Updates/Download/PackageFiles/" + "a"*36 + "/" + name
    error = f'create_hard_link: The request is not supported. "{src}" "{path}{name}"'
    code = "8b889" if name else "6c4fb"
    msg = json.dumps({"ErrorMessage": error}) if name else "Succeeded with copy retry."
    return f"12/29/2026 01:00:00.{ms:03d}\tp\t{thread}\t-\t-\t{code}\t-\t{msg}\t-"


class OfficeBlocks(unittest.TestCase):
    def test_partial_commit_and_conflicting_packages(self):
        def commit(package, size):
            return ("[1] [exfat-commit] path=/Microsoft Office/Updates/Download/"
                    f"PackageFiles/{package*36}/root/file size={size} entry_dirty=true durable=false")
        lines = [commit("a", 64), commit("a", 80)]
        self.assertEqual(sizes(lines), {"root/file": 80})
        self.assertEqual(sizes(lines + [commit("b", 81)]), {})

    def test_missing_success_is_not_paired(self):
        rows = [event("x", 1), event("y", 2), event("", 102)]
        self.assertEqual(list(delays(rows)), [("y", 100)])

    def test_reject_ambiguous_pairs(self):
        for row in (event("", 0), event("", 2, "2"), event("x", 3)):
            with self.assertRaises(ValueError):
                list(delays([event("x", 1), row]))

    def test_boundaries_and_disagreement(self):
        first = dict(a=65536, b=65537, c=131072, d=131073, e=100)
        out = io.StringIO()
        with redirect_stdout(out):
            report([(k, 100) for k in first], first, dict(first, e=99))
        self.assertEqual(out.getvalue().splitlines()[1:], [
            "unknown 1 100 1 100 - -", "<=64KiB 1 100 1 100 1 1",
            "64..128KiB 2 200 2 200 4 2", ">128KiB 1 100 1 100 3 2"])
