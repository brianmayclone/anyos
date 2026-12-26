"""Regression test for a mode change while the shared-GPU preview is open."""
from pathlib import Path
import struct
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

    def test_screen_in_pieces(self):
        page = 4096
        with tempfile.TemporaryDirectory() as work, tempfile.TemporaryFile() as ram:
            log = Path(work) / "guest"
            log.write_text("[1]   VirtIO GPU: display 1024x3 resource=3 fb=0x5000 (3 pages, scatter-gather)\r\n"
                           "Framebuffer mapped to compositor at 0x20000000 (1024x3, pitch=4096, phys=0x5000)\r\n")
            memory = bytearray(16 * page)
            for i, at in enumerate((0x5000, 0x9000, 0x2000)):
                memory[at:at + page] = bytes((i * 40, 0, 0, 0)) * 1024
            # Something that only begins like the list, and the list itself.
            struct.pack_into("<3Q", memory, 0xC000, 0x5000, 0x5000, 0x5000)
            struct.pack_into("<3Q", memory, 0xD008, 0x5000, 0x9000, 0x2000)
            ram.write(memory)
            ram.flush()
            image = scanout(SimpleNamespace(log=log), ram)()
            self.assertEqual([image.getpixel((7, y))[2] for y in range(3)], [0, 40, 80])


if __name__ == "__main__":
    unittest.main()
