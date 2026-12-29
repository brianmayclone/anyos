"""Small host checks for WXE kernel sampling intervals."""
import unittest

from kernel_samples import interval, interval_symbols


def sample(t, fields, name="a.exe", pd="0x1", total=100):
    return [f"[{t}] wxe samples: {name} {pd} total={total}",
            f"[{t}] wxe kernel samples: {pd} {fields}"]


class Interval(unittest.TestCase):
    def test_skip_missing_and_new_bins(self):
        lines = (sample(1, "40=2 80=1") + sample(2, "40=4") +
                 sample(3, "40=6 80=3 c0=1"))
        self.assertEqual(interval(lines, 1, 3), (("a.exe", "0x1"), [("40", 4)]))

    def test_reject_owner_changes_and_resets(self):
        for middle in (sample(2, "40=3", name="b.exe"), sample(2, "40=3", pd="0x2"),
                       sample(2, "40=1"), sample(2, "40=3", total=99),
                       sample(2, "40=3 40=3"), sample(2, "40=3 bad"),
                       sample(1, "40=3"), sample(2, "40=3")[1:], []):
            lines = sample(1, "40=2") + middle + sample(3, "40=5")
            with self.subTest(middle=middle), self.assertRaises(ValueError):
                interval(lines, 1, 3 if middle else 4)

    def test_symbol_boundaries_and_aliases(self):
        places = [("0", 2), ("40", 3), ("80", 4), ("c0", 5)]
        symbols = ["ffffffff80000000 80 t whole", "ffffffff80000080 30 t short",
                   "ffffffff800000c0 40 T alias", "ffffffff800000c0 40 t other"]
        self.assertEqual(interval_symbols(places, symbols), {"whole": 5, "?": 9})

    def test_interleaved_header(self):
        lines = sample(1, "40=1") + sample(2, "40=2")
        lines.insert(-1, "[2] wxe svc 0x02ab")
        with self.assertRaisesRegex(ValueError, "process header"):
            interval(lines, 1, 2)

    def test_exclude_split_bin_only(self):
        lines = sample(1, "40=1 80=1") + sample(2, "40=2 80=2 80=3")
        self.assertEqual(interval(lines, 1, 2)[1], [("40", 1)])
