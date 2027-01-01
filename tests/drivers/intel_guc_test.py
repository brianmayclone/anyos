# SPDX-License-Identifier: MIT
"""Host checks for Intel model submission and address translation."""
import unittest

from intel_commands import Engine, Fault
from intel_guc import GuC
from intel_gpu import Registers, GUC_LOAD, GUC_MESSAGE
from intel_translation_test import Card


class Messages(unittest.TestCase):
    def setUp(self):
        self.card = Card()
        self.engine = Engine(self.card, 0x2000)
        self.guc = GuC(0x4040)
        self.guc.request(self.engine, [0x4505, 0x1000, 64, 0])
        self.guc.request(self.engine, [0x4505, 0x3000, 64, 1])

    def test_wrap_and_second_message(self):
        self.card.words(0x1000, 0x2000, 0, 0, 64, 60, 20)
        self.card.words(0x203c, 0x40000002)
        self.card.words(0x2000, 0, 0x8000, 0x00100002, 0, 0)
        self.card.words(0x4018, 0x9000)
        self.guc.receive(self.engine)
        self.assertEqual(self.engine.global_dword(0x1010), 20)
        self.assertEqual(self.guc.bell, 0x9000)
        self.assertEqual(self.engine.global_dword(0x3010), 0)

    def test_reset_forgets_transport(self):
        regs = Registers(False)
        regs.write(GUC_MESSAGE + 4, 0x4040)
        regs.write(GUC_LOAD, 17)
        regs.write(GUC_MESSAGE + 4, 0x1000)
        self.assertEqual(regs.guc.pool, 0x4000)
        regs.write(0x941c, 1)
        self.assertIsNone(regs.guc)

    def test_release_and_fence(self):
        self.guc.bell = 0x9000
        self.card.words(0x1000, 0x2000, 0, 0, 64, 0, 12)
        self.card.words(0x2000, 0x200002, 17, 0)
        self.guc.receive(self.engine)
        self.assertIsNone(self.guc.bell)
        self.assertEqual(self.engine.global_dword(0x101c), 17)
        self.assertEqual(self.engine.global_dword(0x1020), 0xf0000000)

    def test_reject_bad_length_or_offset(self):
        for size, head, tail in ((64, 0, 8), (64, 0, 64), (64, 3, 12), (0, 0, 0)):
            self.card.words(0x1000, 0x2000, 0, 0, size, head, tail)
            self.card.words(0x2000, 0x00100002)
            with self.assertRaises(Fault):
                self.guc.receive(self.engine)
            self.assertEqual(self.engine.global_dword(0x1010), head)


class Submission(unittest.TestCase):
    def setUp(self):
        self.card = Card()
        self.engine = Engine(self.card, 0x2000)
        self.engines = {0x2000: self.engine}
        self.guc = GuC(0x1040)
        self.guc.bell = 0x7000
        self.card.words(0x7000, 1)
        self.card.words(0x1000 + 0x5a7c, 0x8000, 0x9000, 8192)
        self.card.words(0x800c, 8176, 0)
        self.card.words(0x8020, 8192, 1)
        self.card.words(0xaff0, 0x30003, 0xb119, 3 << 18, 1)
        self.card.words(0xc024, 0xd000)
        # Store a value through the global address table, then request USER.
        self.card.words(0xd000, 0x10400002, 0xe000, 0, 0x9876, 0x01000000, 0)

    def test_consumed_then_executed(self):
        self.guc.poll(self.engines)
        read = self.engine.global_dword
        self.assertEqual(read(0x800c), 0)
        self.assertEqual(read(0xc01c), 24)
        self.assertEqual(read(0xe000), 0)
        self.engine.run()
        self.assertEqual(read(0xc014), 24)
        self.assertEqual(read(0xe000), 0x9876)
        self.assertEqual(self.card.registers.values[0x44308], 1)
        self.guc.poll(self.engines)
        self.assertFalse(self.engine.queue)

    def test_disabled_doorbell_or_busy_engine(self):
        self.card.words(0x7000, 0)
        self.guc.poll(self.engines)
        self.assertFalse(self.engine.queue)
        self.card.words(0x7000, 1)
        self.engine.queue.append(None)
        self.guc.poll(self.engines)
        self.assertEqual(self.engine.global_dword(0x800c), 8176)
        self.assertEqual(self.engine.queue, [None])

    def test_pipe_notify_and_observed_tail(self):
        self.card.words(0xaff8, 0x1500803)
        self.card.words(0xd000, 0x7a000004, 0x01104100, 0xe000, 0, 9, 0)
        self.guc.poll(self.engines)
        self.assertEqual(self.engine.global_dword(0xc01c), 672)
        self.engine.run()
        self.assertEqual(self.engine.global_dword(0xc014), 672)
        self.assertEqual(self.engine.global_dword(0xe000), 9)
        self.assertEqual(self.card.registers.values[0x44308], 16)

    def test_no_completion_on_overrun(self):
        self.card.words(0xaff8, 1 << 18)
        self.guc.poll(self.engines)
        self.engine.run()
        self.assertTrue(self.guc.failed)
        self.assertEqual(self.engine.done, 0)
        self.assertEqual(self.engine.global_dword(0xe000), 0)
        self.card.words(0x8010, 16)
        self.guc.poll(self.engines)
        self.assertEqual(self.engine.global_dword(0x800c), 0)

    def test_unaligned_tail(self):
        self.card.words(0x8010, 7)
        self.guc.poll(self.engines)
        self.assertTrue(self.guc.failed)
        self.assertEqual(self.engine.global_dword(0x800c), 8176)
        self.assertFalse(self.engine.queue)


if __name__ == '__main__':
    unittest.main()
