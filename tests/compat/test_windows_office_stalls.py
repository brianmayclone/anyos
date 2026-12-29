"""Integration checks with synthetic serial, device and installer records."""
import unittest

from test_windows_office_blocks import event
from test_windows_office_io import snapshot
from windows_office_stalls import windows


def stamp(name, second, ms):
    return event(name, ms).replace("12/29/2026 01:00:00", f"01/01/1970 00:00:{second:02d}")


def measure(start, end, ticks=(1000, 2000, 3000)):
    serial, disk = [], []
    for i, t in enumerate(ticks):
        serial.extend(snapshot(t, i, 120000))
        if i:
            serial[-1] = serial[-1].replace(f"WRITE={i}/{i}/0 ", f"WRITE={i}/{i}/{i} ", 1)
        disk.append(f"{t+20} {t} 0 0 0 0 0 0 0 0 0 {100*i} 0")
    service = [stamp("file", *divmod(start, 1000)), stamp("", *divmod(end, 1000))]
    return list(windows(serial, disk, service))


class OfficeStalls(unittest.TestCase):
    def test_straddling_retry(self):
        left, right = measure(6900, 7050)
        self.assertEqual(left["retry_overlap_ms"], {1: 100})
        self.assertEqual(right["retry_overlap_ms"], {1: 50})
        self.assertEqual(right["peak_us_tid"]["02ba"], (120000, 42))
        self.assertEqual(right["fs_slow_completions"], {"WRITE": 1})
        self.assertEqual(right["host_busy_ms"], 100)

    def test_exact_boundary_and_threshold(self):
        self.assertEqual(measure(6901, 7000), [])
        self.assertEqual([w["boot_end_ms"] for w in measure(6900, 7000)], [2000])
        self.assertEqual([w["boot_end_ms"] for w in measure(7000, 7100)], [3000])

    def test_peak_unavailable_after_missing_tick(self):
        row, = measure(6950, 7150, (1000, 3000))
        self.assertIsNone(row["peak_us_tid"])
        self.assertEqual(row["retry_overlap_ms"], {1: 200})
        self.assertEqual(row["guest_span_ms"], 2000)
        self.assertEqual(row["fs_slow_completions"], {"WRITE": 1})

    def test_incomplete_coverage(self):
        with self.assertRaisesRegex(ValueError, "outside guest coverage"):
            measure(7900, 8100)
