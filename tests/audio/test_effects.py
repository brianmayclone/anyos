# SPDX-License-Identifier: MIT
"""Offline checks for continuous-phase resampling of short PCM impulses."""
from contextlib import redirect_stdout
import io
from pathlib import Path
import struct
import tempfile
import unittest
import wave
import zipfile

from effects import compare


def wav(rate, channels, samples):
    buffer = io.BytesIO()
    with wave.open(buffer, "wb") as stream:
        stream.setparams((channels, 2, rate, 0, "NONE", ""))
        stream.writeframes(struct.pack(f"<{len(samples)}h", *samples))
    return buffer.getvalue()


class Effects(unittest.TestCase):
    # Gain 3/8. The first impulse ends with a clamped sample, then the
    # second starts one third of a source frame into its first interval.
    first = (0, 3000, 2250, -2250, -2250)
    second = (2250, -2250, -750, 0)
    gap = (0, 0)
    signal = first + gap + second + gap

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.capture = Path(temp.name) / "capture.wav"
        self.archive = Path(temp.name) / "impulses.zip"
        with zipfile.ZipFile(self.archive, "w") as archive:
            archive.writestr("a.wav", wav(32000, 1, (0, 12000, -6000)))
            archive.writestr("b.wav", wav(32000, 1, (12000, -6000, 0)))
            archive.writestr("silent.wav", wav(32000, 1, (0, 0, 0)))

    def check(self, left, right=None, first="a.wav"):
        frames = zip(left, left if right is None else right)
        pcm = [value for frame in frames for value in frame]
        self.capture.write_bytes(wav(48000, 2, pcm))
        with redirect_stdout(io.StringIO()):
            return compare(self.capture, self.archive, [first, "b.wav"], len(self.gap))

    def test_continuous_phase(self):
        self.assertIsNone(self.check(self.signal))
        with self.assertRaises(ValueError):
            self.check(self.first + self.gap + (4500, 0, -1500, 0) + self.gap)

    def test_channels_and_waveform(self):
        with self.assertRaises(ValueError):
            self.check(self.signal, (1,) + self.signal[1:])
        with self.assertRaises(ValueError):
            self.check((12000,) + self.signal[1:])
        with self.assertRaises(ValueError):
            self.check(tuple(-x for x in self.signal))

    def test_zero_energy(self):
        with self.assertRaises(ValueError):
            self.check((0,) * len(self.signal))
        with self.assertRaises(ValueError):
            self.check(self.signal, first="silent.wav")

    def test_length_and_silence(self):
        for data in (self.signal[:-1], self.signal + (0,),
                     self.first + (1, 0) + self.second + self.gap,
                     self.signal[:-1] + (1,)):
            with self.subTest(data=data), self.assertRaises(ValueError):
                self.check(data)


if __name__ == "__main__":
    unittest.main()
