# SPDX-License-Identifier: MIT
"""Host checks for Intel model address translation."""
import struct
from types import SimpleNamespace
import unittest

from intel_commands import Engine, Fault


class Card:
    def __init__(self):
        self.ram = bytearray(32 * 4096)
        self.table = bytearray((8 << 20) + 32 * 8)
        self.registers = SimpleNamespace(values={}, again={})
        for i in range(32):
            struct.pack_into('<Q', self.table, (8 << 20) + 8*i, 4096*i | 1)

    def memory(self, at, size):
        if 0 <= at and at + size <= len(self.ram):
            return memoryview(self.ram)[at:at + size]

    def words(self, at, *values):
        struct.pack_into(f'<{len(values)}I', self.ram, at, *values)


class Translation(unittest.TestCase):
    def test_remap_before_reuse(self):
        for command in ((0x7A000004, 1 << 18, 0, 0, 0, 0), (0x13040002, 0, 0, 0)):
            with self.subTest(command=command):
                card = Card()
                engine = Engine(card, 0x2000)
                c = SimpleNamespace(top=4096, descriptor=7 << 32, start=0, head=0,
                                    tail=len(command)*4, size=4096, batch=[], guc=False)
                for i in range(1, 5):
                    card.words(i*4096, (i+1)*4096 | 1)
                card.words(0, *command)
                self.assertEqual(engine.place(c, 42)[0], 5*4096 + 42)
                card.words(3*4096, 6*4096 | 1)
                card.words(6*4096, 7*4096 | 1)
                self.assertEqual(engine.place(c, 42)[0], 5*4096 + 42)
                self.assertTrue(engine.execute(c))
                engine.store(c, 42, b'new', False)
                self.assertEqual(card.memory(5*4096 + 42, 3), bytes(3))
                self.assertEqual(card.memory(7*4096 + 42, 3), b'new')


if __name__ == '__main__':
    unittest.main()
