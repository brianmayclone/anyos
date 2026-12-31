"""Host controls for Mesa's hardware lab results."""
import argparse
import re
import unittest

from graphics import i915_chip, program_result, programs


class GraphicsResult(unittest.TestCase):
    def test_render_node(self):
        chip = i915_chip("9b41")
        self.assertEqual(programs(chip)[1], "EGL_PLATFORM=surfaceless /usr/bin/gles --i915-chip 9B41")
        self.assertEqual(programs()[1], "EGL_PLATFORM=surfaceless /usr/bin/gles")
        for value in ("0000", "9B4", "9B410", "9B4G", "9B41\n"):
            with self.assertRaises(argparse.ArgumentTypeError):
                i915_chip(value)
        pattern = program_result("i915", chip=chip)
        result = ("copy engine: result 0, 0 of 1048576 words wrong\n"
                  "GLES device: /dev/dri/renderD128 i915 8086:9B41\n"
                  "GLES renderer: Mesa Intel(R) UHD Graphics\n"
                  "GLES submitted, error 0\n"
                  "GLES picture: 0 of 4032 pixels wrong, error 0\nCLIENT PASS")
        self.assertRegex(result, pattern)
        for marker, wrong in (("9B41", "9BC4"), ("9B41", "9B411"), ("8086", "1002"),
                              ("i915", "xe"), ("renderD128", "renderD129"),
                              ("Mesa Intel(R)", "llvmpipe"), ("GLES device", "missing")):
            with self.subTest(marker=marker):
                self.assertNotRegex(result.replace(marker, wrong), pattern)

    def test_intel_requires_rendering(self):
        pattern = program_result("i915")
        good = ("copy engine: result 0, 0 of 1048576 words wrong\n"
                "GLES renderer: Mesa Intel(R) UHD Graphics\n"
                "GLES submitted, error 0\n"
                "GLES picture: 0 of 4032 pixels wrong, error 0\n"
                "CLIENT PASS")
        self.assertRegex(good, pattern)
        for marker, bad in [
            ("Mesa Intel(R) UHD Graphics", "llvmpipe"),
            ("submitted, error 0", "submitted, error 502"),
            ("0 of 4032", "1 of 4032"),
            ("4032", "4096"),
            ("wrong, error 0", "wrong, error 0502"),
            ("CLIENT PASS", "CLIENT FAIL"),
        ]:
            with self.subTest(marker=marker):
                self.assertNotRegex(good.replace(marker, bad), pattern)
        short = re.sub("GLES picture: .*", "", good)
        self.assertNotRegex(short, pattern)
        self.assertRegex(short, program_result("i915", custom=True))


if __name__ == "__main__":
    unittest.main()
