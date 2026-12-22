"""AirSim timing must describe a complete capture and the adapter UE4 chose."""
import unittest

from airsim_frames import capture, selected_adapter


class CaptureTest(unittest.TestCase):
    def test_selects_renderer_over_available_hardware(self):
        chosen = "LogD3D11RHI: Adapter Name: Virtio-GPU Venus (NVIDIA)\n"
        lines = ["VirtIO GPU: VIRGL 3D acceleration available\n",
                 "LogD3D11RHI: 0. 'Other GPU' (Feature Level 11_0)\n",
                 chosen, chosen]
        self.assertEqual(selected_adapter(lines), "Virtio-GPU Venus (NVIDIA)")
        with self.assertRaises(ValueError):
            selected_adapter(lines[:2])
        with self.assertRaises(ValueError):
            selected_adapter(lines + ["LogD3D11RHI: Adapter Name: Different GPU\n"])

    def test_capture_length_precedes_warmup_and_excludes_metadata(self):
        lines = ["FrameTime\n", "200\n", "10\n", "20\n", "FrameTime\n", "metadata\n"]
        self.assertEqual(capture(lines, 1, 3), (2, 0.03))
        with self.assertRaises(ValueError):
            capture(lines, 1, 4)
        with self.assertRaises(ValueError):
            capture(lines, 1, 2)


if __name__ == "__main__":
    unittest.main()
