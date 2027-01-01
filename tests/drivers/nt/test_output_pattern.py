# SPDX-License-Identifier: MIT
"""Host controls for the WDDM output references."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image

import display
from output_pattern import generate, picture


class Pattern(unittest.TestCase):
    def test_channels_and_wrap(self):
        image = picture(258, 259)
        self.assertEqual(image.getpixel((255, 1)), (254, 1, 255))
        self.assertEqual(image.getpixel((257, 258)), (3, 2, 1))
        self.assertEqual(image.getpixel((256, 256)), (0, 0, 0))

    def test_both_against_output_oracle(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work) / "refs"
            generate(folder, 259, 257)
            for turn in (1, 2):
                with Image.open(folder / f"expected-{turn}.png") as image:
                    self.assertEqual(image.size, (259, 257))
                    path = Path(work) / "check.ppm"

                    class Synthetic:
                        def send(self, command):
                            image.save(path, "PPM")

                    with patch.object(display.time, "sleep"):
                        display.compare(Synthetic(), path, moved=64 * (turn - 1))
            with self.assertRaises(FileExistsError):
                generate(folder, 320, 240)

    def test_invalid_mode(self):
        for size in [(0, 720), (1, 1), (1024, 4097)]:
            with self.assertRaises(ValueError):
                picture(*size)


if __name__ == "__main__":
    unittest.main()
