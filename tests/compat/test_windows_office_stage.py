"""Synthetic host tests for the private WXE setup timing reader."""
from contextlib import redirect_stdout
from io import StringIO
import json
import unittest

from windows_office_stage import LABELS, align, counters, groups, report


def sample(utc, boot, value):
    fields = " ".join(f"{key}={value}/{value}" for key in LABELS)
    return f"[{boot}] wxe io utc_ms={utc} boot_ms={boot} {fields}"


def event(code, message):
    return "\t".join(["01/01/1970 00:00:02.500", "", "", "", "", code, "", message, ""])


class StageTimes(unittest.TestCase):
    def test_group_uses_embedded_end_and_preserves_offset(self):
        for stamp in ("1970-01-01 00:00:04.500", "1970-01-01T01:00:04.500+01:00"):
            with self.subTest(stamp=stamp):
                data = {"function": "CDownloadManager.ProcessGroup", "time": stamp,
                        "duration": "00h:00m:01s:005ms:125us", "count": {"tasks": 11}}
                context = json.dumps({"message": json.dumps(data)})
                line = event("6la6o", "Report " + json.dumps({"ContextData": context}))
                self.assertEqual(list(groups([line])), [(11, 3494.875, 4500)])

    def test_missing_and_duplicate_fields_discard_entire_record(self):
        a = sample(1000, 100, 1)
        b = sample(2000, 1100, 2)
        c = sample(3000, 2100, 3)
        rows = [a, b[:-1], b.replace("02ba=", "02b9="), c]
        self.assertEqual([r[0] for r in counters(rows)], [1000, 3000])

    def test_clock_change_or_nonincreasing_boot_time(self):
        for utc, boot in [(1001, 99), (1001, 100), (1000, 101), (2021, 1100)]:
            with self.subTest(utc=utc, boot=boot), self.assertRaisesRegex(ValueError, "clock"):
                list(counters([sample(1000, 100, 1), sample(utc, boot, 2)]))

    def test_reset_in_either_column(self):
        for field in ("0/2", "2/0"):
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "backwards"):
                list(counters([sample(1000, 100, 1), sample(2000, 1100, 2).replace("2/2", field, 1)]))

    def test_marker_needs_corresponding_increase(self):
        marker = event("8b889", "create_hard_link: unsupported")
        start = sample(2000, 100, 1)
        end = sample(3000, 1100, 2)
        with redirect_stdout(StringIO()):
            align(list(counters([start, end])), [marker])
        with self.assertRaisesRegex(ValueError, "increase"):
            align(list(counters([start, end.replace("02d3=2/2", "02d3=2/1")])), [marker])
        with self.assertRaisesRegex(ValueError, "no hard link"):
            align(list(counters([start, end])), [])

    def test_only_interior_deltas_and_no_extrapolation(self):
        points = list(counters(sample(t, t, n) for t, n in [(1000, 1), (2000, 3), (4000, 8), (5000, 19)]))
        with redirect_stdout(StringIO()) as output:
            report(points, 11, 1000.5, 4999.5)
        self.assertIn("covered 2000..4000 (2000 ms), 2 snapshots, largest gap 2000 ms", output.getvalue())
        self.assertIn("02b9 ReadFile 5 ms 5 calls", output.getvalue())
        with self.assertRaisesRegex(ValueError, "insufficient"):
            report(points, 11, 2001, 4999)


if __name__ == "__main__":
    unittest.main()
