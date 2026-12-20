"""Regression test for a mode change while the shared-GPU preview is open."""
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest

from shared_gpu import scanout


class PreviewTest(unittest.TestCase):
    def test_move_and_resize(self):
        with tempfile.TemporaryDirectory() as work, tempfile.TemporaryFile() as ram:
            log = Path(work) / "guest"
            prefix = "Framebuffer mapped to compositor at 0x20000000 "
            log.write_text(prefix + "(1x1, pitch=4, phys=0x0)\r\n")
            ram.write(bytes((0, 0, 255, 255, 255, 0, 0, 255, 0, 255, 0, 255)) + bytes(4))
            ram.flush()
            frame = scanout(SimpleNamespace(log=log), ram)
            self.assertEqual(frame().getpixel((0, 0)), (255, 0, 0))
            with log.open("a") as out:
                out.write(prefix + "(2x")
                out.flush()
                self.assertEqual(frame().size, (1, 1))
                out.write("1, pitch=12, phys=0x4)\r\n")
            image = frame()
            self.assertEqual(image.size, (2, 1))
            self.assertEqual(image.getpixel((0, 0)), (0, 0, 255))
            self.assertEqual(image.getpixel((1, 0)), (0, 255, 0))


if __name__ == "__main__":
    unittest.main()
