"""Offline regression checks for the QEMU HDA WAV capture harness."""
import unittest

from playback import CARDS, card_options, hda_cursors, stereo_discontinuities


class HdaCapture(unittest.TestCase):
    def test_sink_clock_is_only_for_selected_hda_models(self):
        for name in ("hda", "ich9"):
            sink = card_options(name)
            self.assertIn("use-timer=off", sink[3])
            self.assertNotIn("debug=", sink[1])
            probe = card_options(name, clock="codec", trace=True)
            self.assertIn("use-timer=on", probe[3])
            self.assertIn("debug=2", probe[1])
            self.assertEqual(probe[-2:], ["-trace", "enable=hda_audio_overrun"])
            self.assertNotIn("use-timer", CARDS[name][3])
        for name in ("usb", "ac97"):
            self.assertEqual(card_options(name, trace=True), CARDS[name])

    def test_wrap_restart_idle_and_host_drop(self):
        totals, overruns = hda_cursors([
            "intel-hda: st #4: start 1 (ring buf 131072 bytes)",
            "intel-hda: read  OUT4 LPIB       : 0x1f000 (ffffffff)",
            "intel-hda: read  IN0 LPIB        : 0x800 (ffffffff)",
            "intel-hda: read  OUT4 LPIB       : 0x1f000 (ffffffff)",
            "hda_audio_overrun st dac",
            "intel-hda: read  OUT4 LPIB       : 0x400 (ffffffff)",
            "intel-hda: st #4: stop 1",
            "intel-hda: read  OUT4 LPIB       : 0x800 (ffffffff)",
            "intel-hda: st #4: start 1 (ring buf 131072 bytes)",
            "intel-hda: read  OUT4 LPIB       : 0x600 (ffffffff)",
            "intel-hda: st #4: stop 1",
        ])
        self.assertEqual(totals, [131072 + 1024, 1536])
        self.assertEqual(overruns, 1)

    def test_stereo_repetition_and_interior_discontinuity(self):
        pattern = [0, 0, 500, -500] * 240
        pcm = [0] * 64 + pattern * 180
        self.assertEqual(stereo_discontinuities(pcm), 0)
        pcm[5000] += 5
        self.assertEqual(stereo_discontinuities(pcm), 2)
        self.assertIsNone(stereo_discontinuities(pcm[:-2]))

    def test_reject_out_of_bounds_and_misaligned_positions(self):
        for cursor in ["0x20000", "0x1"]:
            with self.assertRaisesRegex(RuntimeError, "DMA cursor"):
                hda_cursors(["st #4: start 1 (ring buf 131072 bytes)",
                             f"read OUT4 LPIB : {cursor}", "st #4: stop 1"])


if __name__ == "__main__":
    unittest.main()
