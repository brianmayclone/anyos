"""Offline regression checks for the Surf guest audio measurements."""
import array
import tempfile
import unittest
import wave
from pathlib import Path

from guest_av_sync import tones
from guest_media import check_audio, check_buffer_holds, check_pause_audio


class BufferHoldTest(unittest.TestCase):
    def test_one_stationary_clock_per_track_in_either_order(self):
        audio = b"clip-held 3.739 3.739 /audio.webm\r\n"
        video = b"clip-held 3.739 3.739 /video.webm\r\n"
        mp4 = video.replace(b".webm", b".mp4")
        check_buffer_holds(audio + video, False)
        check_buffer_holds(mp4 + audio, True)
        for log in (audio, audio + audio, audio + mp4, audio + video + video,
                    audio + video.replace(b"3.739 /", b"3.740 /"),
                    video + audio.replace(b"3.739", b"0")):
            with self.subTest(log=log), self.assertRaises(RuntimeError):
                check_buffer_holds(log, False)


class MutedPlaybackTest(unittest.TestCase):
    def test_right_channel_at_end_of_muted_capture(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "muted.wav"
            samples = array.array("h", [0]) * (6 * 48_000 * 2)
            samples[-1] = -101
            with wave.open(str(path), "wb") as wav:
                wav.setparams((2, 2, 48_000, 0, "NONE", "not compressed"))
                wav.writeframes(samples)
            with self.assertRaisesRegex(RuntimeError, "unmuted autoplay"):
                check_audio(path, seek=False, stall=False, volume=False, silent_autoplay=True)


class PauseAudioTest(unittest.TestCase):
    def test_missing_short_and_partial_stereo_windows_fail(self):
        for count in (0, 2, 28_798, 28_801):
            with self.subTest(samples=count), self.assertRaises(RuntimeError):
                check_pause_audio(array.array("h", [0]) * count)

    def test_threshold_applies_to_both_channels_at_minimum_length(self):
        samples = array.array("h", [-100, 100]) * 14_400
        check_pause_audio(samples)
        for channel in (0, 1):
            for value in (-32768, -101, 101):
                window = samples[:]
                window[-2 + channel] = value
                with self.subTest(channel=channel, value=value), self.assertRaises(RuntimeError):
                    check_pause_audio(window)


class ToneTimingTest(unittest.TestCase):
    def test_last_millisecond_must_be_complete(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "end.wav"
            for frames in (47, 48, 49):
                with self.subTest(frames=frames):
                    with wave.open(str(path), "wb") as wav:
                        wav.setparams((2, 2, 48_000, 0, "NONE", "not compressed"))
                        wav.writeframes(bytes(48 * 4))
                        wav.writeframes(array.array("h", [2000, 2000]) * frames)
                    heard = tones(path, [(0.5 + frames / 48_000, path.stat().st_size)])
                    self.assertEqual(len(heard), int(frames >= 48))
                    if heard:
                        self.assertAlmostEqual(heard[0], 0.5)

    def test_only_observations_containing_the_detected_millisecond_count(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "capture.wav"
            with wave.open(str(path), "wb") as wav:
                wav.setparams((2, 2, 48_000, 0, "NONE", "not compressed"))
                wav.writeframes(bytes(14_400 * 4))
                wav.writeframes(array.array("h", [2000, 2000]) * 96)
            onset = 44 + 14_400 * 4
            early = [(0.0, 44), (0.4, onset), (0.45, onset + 47 * 4)]
            self.assertEqual(tones(path, early), [])
            captured = [(0.501, onset + 48 * 4), (0.504, onset + 96 * 4)]
            self.assertEqual(tones(path, captured), [0.5])
            self.assertEqual(tones(path, early + captured), [0.5])


if __name__ == "__main__":
    unittest.main()
