# SPDX-License-Identifier: MIT
"""Host checks for the guest-only desktop proof protocol."""
from pathlib import Path
import unittest
from unittest.mock import patch
import desktop_photo
from tempfile import TemporaryDirectory

from desktop_photo import request, prove_desktop


class Guest:
    log = Path(__file__)
    offset = 123

    def __init__(self, answer):
        self.answer = answer

    def key(self, key):
        assert key == "ctrl-alt-f12"

    def wait(self, pattern, timeout):
        self.offset += 42
        return self.answer


class Proof(unittest.TestCase):
    saved = (b"DESKTOP_PNG saved /System/var/desktop-1.png 1920x1080 "
             b"card=true bdf=0000 pci=1234:5678 surface=true glass=true\r\n")
    expected = ("0000", "1234:5678")

    def test_exact_identity(self):
        guest = Guest(self.saved)
        self.assertEqual(request(guest, 1, expected=self.expected, glass=True),
                         self.saved.strip().decode())
        self.assertEqual(guest.offset, 123)

    def test_no_false_success(self):
        for old in [b"card=true", b"surface=true", b"glass=true", b"bdf=0000",
                    b"pci=1234:5678", b"desktop-1.png", b"1920x1080"]:
            answer = self.saved.replace(old, old.replace(b"true", b"false")
                                        if b"true" in old else b"wrong")
            guest = Guest(answer)
            with self.assertRaises(RuntimeError, msg=old):
                request(guest, 1, expected=self.expected, glass=True)
            self.assertEqual(guest.offset, 123)

    def test_desktop_requires_probe_and_same_frame_glass(self):
        with TemporaryDirectory() as folder:
            guest = Guest(self.saved)
            guest.log = Path(folder) / "verify.log"
            guest.log.write_bytes(b"NT display: the desktop is on this card, 1920x1080\r\n")
            with self.assertRaises(RuntimeError):
                prove_desktop(guest, 1, self.expected, (1920, 1080))
            guest.log.write_bytes(b"compositor: Vulkan 2D pixel test passed\r\n")
            with self.assertRaisesRegex(RuntimeError, "Missing complete"):
                prove_desktop(guest, 1, self.expected, (1920, 1080))
            probe = guest.log.read_bytes()
            good = b"DESKTOP_COMPOSE gpu=2 cpu=0\r\n"
            guest.log.write_bytes(probe + b"DESKTOP_COMPOSE gpu=1 cpu=1\n" + good)
            with self.assertRaisesRegex(RuntimeError, "CPU composition"):
                prove_desktop(guest, 1, self.expected, (1920, 1080))
            guest.log.write_bytes(probe + good)
            self.assertEqual(prove_desktop(guest, 1, self.expected, (1920, 1080)),
                             self.saved.strip().decode())
            with self.assertRaises(RuntimeError):
                prove_desktop(guest, 1, self.expected, (1920, 108))
            for field in (b"surface", b"glass", b"card"):
                guest.answer = self.saved.replace(field + b"=true", field + b"=false")
                with self.assertRaises(RuntimeError):
                    prove_desktop(guest, 1, self.expected, (1920, 1080))

    def test_collected_image_must_have_nonblack_rgb(self):
        from PIL import Image
        with TemporaryDirectory() as folder, patch.object(desktop_photo, "Overlay"), \
                patch.object(desktop_photo, "extract"):
            path = Path(folder) / "photo.png"
            picture = Image.new("RGBA", (16, 8), (0, 0, 0, 255))
            picture.putpixel((0, 0), (0, 0, 0, 0))
            picture.save(path)
            with self.assertRaisesRegex(RuntimeError, "black"):
                desktop_photo.collect(None, 1, path)
            picture.putpixel((15, 7), (0, 16, 0, 255))
            picture.save(path)
            self.assertEqual(desktop_photo.collect(None, 1, path), (16, 8))

    def test_partial_or_malformed(self):
        for answer in [self.saved[:-2], self.saved.replace(b"true\r", b"trueX\r"),
                       b"DESKTOP_PNG busy\n", b"DESKTOP_PNG cancelled\n",
                       b"DESKTOP_PNG saved /System/var/desktop-1.png garbage glass=trueX\n"]:
            with self.assertRaises(RuntimeError):
                request(Guest(answer), 1)


if __name__ == "__main__":
    unittest.main()
