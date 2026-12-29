"""Synthetic checks for the second Office timing experiment."""
import unittest

from windows_office_io import FS, joined, uncertain_intervals
from windows_office_stage import LABELS


def snapshot(tick, n, peak):
    io = " ".join(f"{key}={n}/{n}" for key in LABELS)
    fs = " ".join(f"{key}={n}/{n}/0" for key in FS)
    sizes = f"{peak}/42/0/{n}/0/0/0"
    return [
        f"wxe io utc_ms={tick+5000} boot_ms={tick} {io}",
        f"wxe peak_us_tid boot_ms={tick} 02b9={sizes} 02ba={sizes} "
        f"0106=0/0 0003=0/0 position_us={n}/{n}",
        f"fs io boot_ms={tick} {fs}",
    ]


class OfficeIO(unittest.TestCase):
    def setUp(self):
        self.lines = snapshot(1000, 1, 150000) + snapshot(2000, 3, 5000)
        self.disk = ["100 1000 0 0 0 0 0 0 0 0 8 12 17",
                     "200 - 0 0 0 0 0 0 0 0 0 15 18",
                     "1100 2000 0 0 0 0 0 0 0 0 0 50 80"]

    def test_resettable_peaks_and_host_busy(self):
        marks, peaks, fs, host = joined(self.lines, self.disk)
        self.assertEqual(len(marks), 2)
        self.assertEqual(peaks[2000]["02ba"], (5000, 42, 0, 3, 0, 0, 0))
        self.assertEqual(fs[2000]["DISK"], (3, 3, 0))
        self.assertEqual(host[2000], (1100, 50))

    def test_missing_duplicate_and_damaged_records(self):
        for index in range(3):
            for replacement in ([], [self.lines[index]] * 2, [self.lines[index][:-1]]):
                with self.subTest(index=index, count=len(replacement)), self.assertRaises(ValueError):
                    joined(self.lines[:index] + replacement + self.lines[index+1:], self.disk)

    def test_regression_in_one_cumulative_field(self):
        for old, new in (("3/0/0/0", "0/0/0/0"), ("DISK=3", "DISK=0"),
                         ("position_us=3", "position_us=0")):
            with self.subTest(field=old), self.assertRaisesRegex(ValueError, "counter reset"):
                joined([line.replace(old, new) for line in self.lines], self.disk)

    def test_invalid_host_alignment(self):
        for change in ("1100 3000", "1100 1000", "1100 1500,2000", "130 2000"):
            with self.subTest(change=change), self.assertRaises(ValueError):
                joined(self.lines, self.disk[:-1] + [self.disk[-1].replace("1100 2000", change)])

    def test_invalid_host_counters(self):
        for last in ("1100 2000 1 2", self.disk[-1].replace("50 80", "14 80")):
            with self.assertRaises(ValueError):
                joined(self.lines, self.disk[:-1] + [last])

    def test_missing_whole_tick_keeps_cumulative_delta(self):
        lines = snapshot(1000, 1, 150000) + snapshot(3000, 4, 5000)
        disk = self.disk[:-1] + [self.disk[-1].replace("1100 2000", "2100 3000")]
        marks, _, phases, _ = joined(lines, disk)
        self.assertEqual(uncertain_intervals([m[1] for m in marks]), {3000: 2000})
        self.assertEqual(phases[3000]["WRITE"][1] - phases[1000]["WRITE"][1], 3)

    def test_irregular_periods(self):
        self.assertEqual(uncertain_intervals([1, 1001, 3000, 6200, 7200]), {6200: 3200})
        with self.assertRaises(ValueError):
            uncertain_intervals([1, 1000])
