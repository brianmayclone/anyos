# SPDX-License-Identifier: MIT
"""Check that the requested clipboard probe produced the successful result."""
from unittest import TestCase
from unittest.mock import Mock

from finder_windows_clipboard import windows


class ClipboardProcess(TestCase):
    def run_probe(self, bits, output):
        guest = Mock()
        guest.command.return_value = output
        windows(guest, bits, "gfinder")
        guest.command.assert_called_once_with(
            f"wxe run /system/bin/clip{bits}.exe gfinder", expected_status=0)

    def test_width_and_identity(self):
        for bits, abi in ((32, "pe32"), (64, "pe32+")):
            launch = f"wxe spawn: '/system/bin/clip{bits}.exe' -> T42 ({abi}, 99 pages)\n".encode()
            result = b"wxe run: process 42 exited with 0\n"
            self.run_probe(bits, launch + result)
            for bad in (result, launch, result + launch, launch * 2 + result,
                        launch + result * 2, launch + result.replace(b"42", b"43"),
                        launch + result.replace(b"with 0", b"with 20"),
                        launch.replace(b"clip", b"other") + result,
                        launch.replace(b"pe32", b"pe32+") + result):
                with self.subTest(bits=bits, bad=bad), self.assertRaises(RuntimeError):
                    self.run_probe(bits, bad)
