# SPDX-License-Identifier: MIT
"""Observe the Intel model panel through a real frame latch."""
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import Mock

from intel_gpu import PIPES, REGISTERS, Registers, brightness, save
from intel_panel import Capture, panel
from intel_translation_test import Card


class PanelTest(unittest.TestCase):
    def setUp(self):
        card = self.card = Card()
        card.panel, card.joined = True, False
        card.registers = self.reg = Registers(True)
        self.args = (card, PIPES, REGISTERS, brightness)
        for at in (0x6F400, 0x7F008, 0x64000, 0xC8250):
            self.reg.write(at, 1 << 31)
        self.reg.write(0xC7204, 1)
        self.reg.write(0xC8254, 100)
        self.reg.write(0xC8258, 40)
        self.reg.write(0x6001C, 32 << 16 | 32)
        self.reg.write(0x70190, 32 << 16 | 32)
        self.reg.write(0x70180, 0x84000000)
        self.reg.write(0x70188, 4)
        self.reg.write(0x7019C, 4096)
        for page, physical in enumerate((7, 11, 5, 9), 1):
            struct.pack_into('<Q', card.table, REGISTERS + page * 8, physical * 4096 | 1)

    def frame(self):
        self.reg.started[PIPES[0]] -= 1
        self.reg.tick()

    def check_pixels(self, points):
        expected = bytearray(33 * 33 * 4)
        for index, (x, y, page, offset) in enumerate(points, 1):
            self.card.words(page * 4096 + offset, index)
            struct.pack_into('<I', expected, (y * 33 + x) * 4, index)
        self.frame()
        self.assertEqual(panel(*self.args), (PIPES[0], 4096, expected, 33, 33))

    def test_linear(self):
        self.check_pixels([(1, 0, 7, 4), (0, 16, 11, 0), (32, 32, 5, 128)])

    def test_y_tiles(self):
        self.reg.write(0x70180, 0x84001000)
        self.reg.write(0x70188, 2)
        self.check_pixels([(4, 0, 7, 512), (31, 31, 7, 4092), (32, 0, 11, 0),
                           (0, 32, 5, 0), (32, 32, 9, 0)])

    def test_pending_and_unmapped(self):
        with self.assertRaisesRegex(ValueError, 'flip'):
            panel(*self.args)
        self.frame()
        struct.pack_into('<Q', self.card.table, REGISTERS + 16, 0)
        with self.assertRaisesRegex(ValueError, 'unmapped'):
            panel(*self.args)

    def test_two_frames_same_address_after_stop(self):
        from PIL import Image
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            capture = Capture(work / "model.png")
            for turn in (1, 2):
                if turn == 2:
                    (work / "panel-restart.request").touch()
                    capture.poll(1.5, *self.args, save)
                    self.assertTrue((work / "panel-restart.ready").exists())
                    self.reg.write(0x7019C, 4096)
                self.card.words(7 * 4096, turn << 16 | 0x0304)
                self.frame()
                self.reg.write(0x701AC, 0)  # read only
                (work / f"panel-{turn}.request").touch()
                capture.poll(turn, *self.args, save)
                with Image.open(work / f"panel-{turn}.png") as image:
                    self.assertEqual(image.getpixel((0, 0)), (turn, 3, 4))

    def test_dark(self):
        self.frame()
        self.reg.write(0xC8258, 0)
        with self.assertRaisesRegex(ValueError, 'backlight'):
            panel(*self.args)

    def test_no_second_capture_without_new_flip(self):
        self.frame()
        with tempfile.TemporaryDirectory() as folder:
            capture = Capture(Path(folder) / 'picture.png')
            save = Mock()
            for turn in (1, 2):
                if turn == 2:
                    self.reg.write(0x7019C, 4096)  # a late flip before the stop
                    (Path(folder) / 'panel-restart.request').touch()
                self.frame()
                (Path(folder) / f'panel-{turn}.request').touch()
                capture.poll(turn, *self.args, save)
            save.assert_called_once()
            self.assertIn('pipe 70000', (Path(folder) / 'panel-1.result').read_text())
            self.assertIn('FAIL no new flip', (Path(folder) / 'panel-2.result').read_text())


if __name__ == '__main__':
    unittest.main()
