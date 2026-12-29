"""Offline checks for the 750 Hz AC97 control."""
import math
import unittest

from pcm24 import verify_tone


class Pcm24Capture(unittest.TestCase):
    cycle = [round(5800 * math.sin(math.tau * i / 64)) for i in range(64)]
    tone = cycle * 750

    def test_silence_outside_complete_tone(self):
        verify_tone([0] * 16 + self.tone + [0] * 128)

    def test_last_crossing_does_not_prove_a_complete_cycle(self):
        short = self.tone[:-24]
        with self.assertRaisesRegex(RuntimeError, "ends before"):
            verify_tone(short)
        with self.assertRaisesRegex(RuntimeError, "incomplete"):
            verify_tone(short + [0] * 152)

    def test_interior_sample_without_new_crossing(self):
        samples = self.tone.copy()
        samples[32016] -= 5
        with self.assertRaisesRegex(RuntimeError, "altered"):
            verify_tone(samples)

    def test_partial_restart_after_silence(self):
        with self.assertRaisesRegex(RuntimeError, "outside"):
            verify_tone(self.tone + [0] * 64 + [-100])


if __name__ == "__main__":
    unittest.main()
