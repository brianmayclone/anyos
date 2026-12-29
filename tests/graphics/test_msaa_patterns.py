"""Host checks for the D3D11 and D3D12 pattern transcript comparison."""
import unittest

from msaa_patterns import compare


def transcript(api, samples, original=False):
    lines = []
    for fmt in ("RGBA8", "RGBA16F", "R11G11B10F", "D32F", "D24S8"):
        lines.append(f"log:MSAA D3D{api} {fmt} x1=1 x2={int(2 in samples)} x4={int(4 in samples)}")
        for count in samples:
            for index in ("fffffffd", "fffffffe", "ffffffff"):
                result = f"00000000 got={count}/{index}"
                if not original and index == "fffffffd":
                    result = "80070057 got=0/00000000"
                lines.append(f"MSAA pattern {fmt} x{count} q={index} hr={result}")
    lines.append(f"MSAA D3D{api} pattern_pairs={5*len(samples)}")
    return "\r\n".join(lines)


class PatternTest(unittest.TestCase):
    def test_complete(self):
        for api in (11, 12):
            for samples in ((2,), (4,), (2, 4)):
                self.assertEqual(compare(transcript(api, samples, True), transcript(api, samples)),
                                 5 * len(samples))

    def test_reject(self):
        good = transcript(11, (4,))
        rows = good.splitlines()
        for bad in (transcript(11, ()), transcript(12, (4,)), transcript(11, (4,), True),
                    good.replace("x1=1", "x1=2"), good.replace("pairs=5", "pairs=4"),
                    good.replace("got=4/fffffffe", "got=4/00000000", 1),
                    good.replace("hr=00000000", "hr=80070057", 1),
                    good.replace(rows[2], rows[3]), good.replace(rows[2], ""),
                    good + "\n" + rows[1], "\n".join(rows[:-1])):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                compare(good, bad)
        empty = transcript(11, ())
        with self.assertRaises(ValueError):
            compare(empty, empty)
