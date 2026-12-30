"""Host controls for Mesa's hardware lab results."""
import re
import unittest

from graphics import program_result


class GraphicsResult(unittest.TestCase):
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
