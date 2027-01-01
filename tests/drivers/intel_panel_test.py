# SPDX-License-Identifier: MIT
"""Observe the Intel model panel through a real frame latch."""
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import Mock

from intel_gpu import FLIP_DONE, Graphics, PIPES, REGISTERS, Registers, brightness, save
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
        self.reg.write(0xC7204, 7)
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

    def firmware_card(self, ident=0x9b41, panel=True, **options):
        gpu = Graphics(ident, None, panel, firmware=0x84000000, **options)
        for fd in gpu.shared.values():
            self.addCleanup(os.close, fd)
        for mapping in (gpu.table, gpu.stolen, gpu.reserved):
            if mapping is not None:
                self.addCleanup(mapping.close)
        return gpu

    def test_firmware_panel_needs_guest_flip_even_after_reset(self):
        for ident in (0x1916, 0x9b41):
            with self.subTest(ident=ident):
                gpu = self.firmware_card(ident, reserved=True)
                for attempt in range(2):
                    if attempt:
                        gpu.reset()
                    regs = gpu.registers
                    self.assertEqual(regs.read(0x6F400), 0x82000006)
                    self.assertEqual(regs.read(0x60400), 0)
                    self.assertEqual(regs.read(0x64000), 0x80000017)
                    self.assertTrue(regs.read(0xC7200) >> 31)
                    self.assertEqual(brightness(regs.values, gpu.joined), (1000, 400))
                    self.assertFalse(regs.programmed)
                    with self.assertRaisesRegex(ValueError, 'no completed guest flip'):
                        panel(gpu, PIPES, REGISTERS, brightness)
                    regs.write(0x7019C, 0)
                    regs.started[PIPES[0]] -= 1
                    regs.tick()
                    frame = panel(gpu, PIPES, REGISTERS, brightness)
                    self.assertEqual(frame[3:], (1024, 768))
                    regs.write(0xC7204, 2)
                    with self.assertRaisesRegex(ValueError, 'backlight off'):
                        panel(gpu, PIPES, REGISTERS, brightness)

    def test_firmware_leaves_external_and_explicit_routes_alone(self):
        self.assertEqual(self.firmware_card(panel=False).registers.read(0x6F400), 0)
        gpu = self.firmware_card(lit={0x6F400: 0x82005006})
        self.assertEqual(gpu.registers.read(0x6F400), 0x82005006)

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

    def test_stopped_pipe_cannot_complete_its_old_pending_flip(self):
        for enable in (0x70008, 0x7F008):
            with self.subTest(enable=enable):
                self.reg.write(0x44408, FLIP_DONE)
                self.reg.write(0x7019C, 4096)
                self.reg.write(enable, 0)
                self.reg.write(enable, 1 << 31)
                self.frame()
                self.assertFalse(self.reg.read(0x44408) & FLIP_DONE)
                with self.assertRaisesRegex(ValueError, 'no completed guest flip'):
                    panel(*self.args)
                self.reg.write(0x7019C, 4096)
                self.frame()
                self.assertTrue(self.reg.read(0x44408) & FLIP_DONE)
                self.assertEqual(panel(*self.args)[1], 4096)

    def test_stopping_one_pipe_preserves_other_and_prepared_flips(self):
        self.reg.write(0x71008, 1 << 31)
        self.reg.write(0x7119C, 8192)
        self.reg.write(0x7F008, 0)
        self.reg.started[PIPES[1]] -= 1
        self.reg.tick()
        self.assertEqual(self.reg.read(0x711AC) & ~4095, 8192)
        self.assertTrue(self.reg.read(0x44418) & FLIP_DONE)
        # A new surface may be prepared while the output is still off.
        self.reg.write(0x7019C, 4096)
        self.reg.write(0x7F008, 0)
        self.reg.write(0x7F008, 1 << 31)
        self.frame()
        self.assertEqual(panel(*self.args)[1], 4096)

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

    def test_invalid_selector_cannot_stop_or_start_pipe_a(self):
        for selector in (1, 2, 3, 7):
            with self.subTest(selector=selector):
                regs = Registers(True)
                regs.write(0x6F400, 1 << 31 | selector << 12)
                regs.write(0x7F008, 1 << 31)
                self.assertFalse(regs.started)
                regs.write(0x70008, 1 << 31)
                regs.write(0x7019C, 4096)
                regs.write(0x7F008, 0)
                self.assertIn(PIPES[0], regs.started)
                self.assertIn(PIPES[0], regs.flips)

    def test_panel_and_enable_use_the_same_pipe(self):
        for selector, pipe in zip((0, 4, 5, 6), (PIPES[0], *PIPES)):
            with self.subTest(selector=selector):
                regs = self.card.registers = Registers(True)
                for at in (0x64000, 0xC8250, 0xC7204, 0xC8254, 0xC8258):
                    regs.write(at, self.reg.values[at])
                regs.write(0x6F400, 1 << 31 | selector << 12)
                regs.write(0x7F008, 1 << 31)
                self.assertEqual(set(regs.started), {pipe})
                regs.write(pipe - 0x10000 + 0x1C, 0)
                regs.write(pipe + 0x180, 0x84000000)
                regs.write(pipe + 0x188, 1)
                regs.write(pipe + 0x19C, 4096)
                regs.started[pipe] -= 1
                regs.tick()
                self.assertEqual(panel(*self.args)[:2], (pipe, 4096))
                regs.write(0x7F008, 0)
                self.assertFalse(regs.started)

    def test_route_failures_identify_the_missing_stage(self):
        self.frame()
        self.card.panel = False
        with self.assertRaisesRegex(ValueError, 'no internal panel'):
            panel(*self.args)
        self.card.panel = True
        for route, reason in [(0, 'disabled.*06f400=00000000'),
                              (0x80007000, 'invalid selector 7.*06f400=80007000'),
                              (0x80005000, 'inactive pipe 71000.*06f400=80005000')]:
            with self.subTest(route=route), self.assertRaisesRegex(ValueError, reason):
                self.reg.write(0x6F400, route)
                panel(*self.args)

    def test_dark_capture_reports_registers_without_saving_pixels(self):
        self.frame()
        self.reg.write(0xC7204, 2)
        self.reg.write(0xC8250, 0)
        with tempfile.TemporaryDirectory() as folder:
            work = Path(folder)
            capture = Capture(work / 'picture.png')
            (work / 'panel-1.request').touch()
            writer = Mock()
            capture.poll(1, *self.args, writer)
            writer.assert_not_called()
            result = (work / 'panel-1.result').read_text()
            self.assertTrue(result.startswith('FAIL panel or backlight off'))
            self.assertIn('0c7204=00000002', result)
            self.assertIn('0c8250=00000000', result)
            self.assertIn('brightness=40/100', result)

    def test_panel_power_and_pwm_do_not_replace_backlight_enable(self):
        self.frame()
        for joined in (False, True):
            with self.subTest(joined=joined):
                self.card.joined = joined
                self.reg.write(0xC8254, (100 << 16 | 40) if joined else 100)
                self.reg.write(0xC7204, 3)
                self.assertEqual(brightness(self.reg.values, joined), (100, 40))
                with self.assertRaisesRegex(ValueError, 'backlight off.*0c7204=00000003'):
                    panel(*self.args)
                self.reg.write(0xC7204, 7)
                self.assertEqual(panel(*self.args)[:2], (PIPES[0], 4096))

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
