# SPDX-License-Identifier: MIT
"""Replay Gen9 RECTLIST surface states against synthetic pages."""
from contextlib import redirect_stdout
import io
import os
import struct
from types import SimpleNamespace
import unittest

import intel_rect
from intel_gpu import Graphics, RESET

BASE = 0x530000
VERTEX = BASE + 2697 * 24
COMMAND = [0x7b000005, 15, 3, 2697, 1, 0, 0]
LINEAR = 0x540000
TILED = 0x10000
INPUT = 0x8d0000
SIZE = 1280 * 720 * 4


class Pages:
    def __init__(self):
        self.data = bytearray(INPUT + SIZE)

    def view(self, context, address, size, global_space):
        if global_space or not 0 <= address < address + size <= len(self.data):
            raise AssertionError('unexpected memory access')
        if address % 4096 + size > 4096:
            raise AssertionError('crossed a page boundary')
        return memoryview(self.data)[address:address + size]


class Rectangles(unittest.TestCase):
    def setUp(self):
        self.engine = Pages()
        self.data = self.engine.data
        self.ctx = SimpleNamespace(surface=BASE, binding=0xfd20, vertex=(BASE, 24))
        struct.pack_into('<II', self.data, BASE + 0xfd20, 0xff00, 0xff40)
        self.surfaces(LINEAR, TILED)
        self.rect(0, 0, 0, 0, 1280, 720)

    def surfaces(self, dst, src):
        for offset, address in [(0xff00, src), (0xff40, dst)]:
            control, flags = ((0x23017000, 0x2000000) if address == TILED
                              else (0x23014000, 0x4000000))
            struct.pack_into('<16I', self.data, BASE + offset, control, flags,
                             0x2cf04ff, 0x13ff, 0, 0, 0, 0x9770000,
                             address, 0, 0x400, 0, 0, 0, 0, 0)

    def rect(self, x, y, sx, sy, width, height, index=0, start=2697):
        for i, (dx, dy) in enumerate(((width, height), (0, height), (0, 0))):
            struct.pack_into('<6f', self.data, BASE + (start + 3*index + i)*24,
                             x + dx, y + dy, (sx + dx)/1280, (sy + dy)/720, 0, 1)

    def test_device_reset_between_completed_copies(self):
        card = Graphics(0x9b41, None, True)
        for fd in card.shared.values():
            self.addCleanup(os.close, fd)
        self.addCleanup(card.table.close)
        self.rect(0, 0, 0, 0, 4, 1)
        self.data[TILED:TILED + 16] = bytes(range(16))

        def submit():
            render = card.registers.engines[0x2000]
            render.view = self.engine.view
            render.global_dword = lambda address: COMMAND[address // 4]
            self.ctx.__dict__.update(guc=True, batch=[], start=0, head=0, tail=len(COMMAND)*4, size=4096)
            self.data[LINEAR:LINEAR + 16] = bytes(16)
            self.assertTrue(render.execute(self.ctx))
            self.assertEqual(self.data[LINEAR:LINEAR + 16], bytes(range(16)))

        log = io.StringIO()
        with redirect_stdout(log):
            card.message(RESET, b'', [])
            submit()
            for n in range(24):
                card.registers.write(0x50000 + 4*n, n)
            card.message(RESET, b'', [])
            submit()
        self.assertEqual(card.resets, 1)
        self.assertEqual(log.getvalue().splitlines(), [
            'device reset: counted=0, total=0',
            'GuC copied 1 rectangle(s)',
            'device reset: counted=1, total=1',
            'GuC copied 1 rectangle(s)',
        ])

    def test_round_trip(self):
        pixels = bytes(range(251)) * (SIZE // 251 + 1)
        self.data[INPUT:INPUT + SIZE] = pixels[:SIZE]
        self.surfaces(TILED, INPUT)
        self.assertTrue(intel_rect.copy(self.engine, self.ctx, COMMAND))
        # Known Y addresses: 4 pixels/column, 32 rows/tile, 40 tiles/row.
        for x, y, offset in [(4, 0, 512), (0, 1, 16), (32, 0, 4096),
                             (0, 32, 40*4096), (31, 31, 4092)]:
            pos = (y*1280 + x)*4
            self.assertEqual(self.data[TILED + offset:TILED + offset + 4], pixels[pos:pos + 4])
        self.surfaces(LINEAR, TILED)
        self.assertTrue(intel_rect.copy(self.engine, self.ctx, COMMAND))
        self.assertEqual(self.data[LINEAR:LINEAR + SIZE], pixels[:SIZE])

    def test_two_partial_copies_preserve_borders(self):
        self.data[LINEAR:LINEAR + SIZE] = b'\xa5' * SIZE
        expected = self.data[:]
        for i, (x, y, sx, sy, w, h) in enumerate([(1021, 4, 29, 30, 11, 6),
                                                (1277, 718, 2, 1, 3, 2)]):
            self.rect(x, y, sx, sy, w, h, i, start=2694)
            for row in range(h):
                for col in range(w):
                    u, v = sx + col, sy + row
                    tile = v//32 * 40 + u//32
                    addr = TILED + tile*4096 + (u//4 % 8)*512 + (v % 32)*16 + (u % 4)*4
                    target = LINEAR + ((y + row)*1280 + x + col)*4
                    pixel = bytes((u, v, row, col))
                    self.data[addr:addr + 4] = expected[addr:addr + 4] = pixel
                    expected[target:target + 4] = pixel
        expected[BASE:LINEAR] = self.data[BASE:LINEAR]
        words = COMMAND.copy()
        words[2:4] = [6, 2694]
        self.assertTrue(intel_rect.copy(self.engine, self.ctx, words))
        self.assertEqual(self.data, expected)

    def test_reject_unsupported_command(self):
        for words in (COMMAND[:-1], [0x7b000005, 4, 1, 0, 1, 0, 0],
                      COMMAND[:2] + [4] + COMMAND[3:], COMMAND[:-1] + [1]):
            self.assertFalse(intel_rect.copy(self.engine, self.ctx, words))
        self.ctx.vertex = BASE, 16
        self.assertFalse(intel_rect.copy(self.engine, self.ctx, COMMAND))

    def test_reject_bad_surface(self):
        self.rect(0, 0, 0, 0, 1, 1)
        for offset, value in [(0, 0x23015000), (0, 0x23054000), (12, 127),
                              (12, 5120), (32, LINEAR + 1), (12, 5123)]:
            with self.subTest(offset=offset, value=value):
                self.surfaces(LINEAR, TILED)
                struct.pack_into('<I', self.data, BASE + 0xff00 + offset, value)
                self.assertFalse(intel_rect.copy(self.engine, self.ctx, COMMAND))

    def test_reject_bad_vertices(self):
        for point in [(1281, 720, 1, 1), (1280, 720, .5, 1), (1280, 720, 1, 1.1),
                      (640, 360, .5, .5), (0, 720, 0, 1), (float('nan'), 720, 1, 1)]:
            with self.subTest(point=point):
                struct.pack_into('<4f', self.data, VERTEX, *point)
                self.assertFalse(intel_rect.copy(self.engine, self.ctx, COMMAND))


if __name__ == '__main__':
    unittest.main()
