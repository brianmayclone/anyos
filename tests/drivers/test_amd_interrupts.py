# SPDX-License-Identifier: MIT
"""python3 tests/drivers/test_amd_interrupts.py: messages of the model of an AMD card, without AMD's headers"""
import os
import select
import unittest

import amd_raphael_copy as copy

NAMES = ("IH_RB_CNTL", "IH_RB_BASE", "IH_RB_BASE_HI", "IH_RB_WPTR", "IH_RB_RPTR", "IH_RB_WPTR_ADDR_LO",
         "IH_RB_WPTR_ADDR_HI", "IH_DOORBELL_RPTR")
BELL, RING, STEP = 0x2F0, 15 << 1, 32


class Names:
    at = {name: i for i, name in enumerate(NAMES)}


class Memory:
    def store(self, *_):
        pass

    def restart(self, *_):
        pass

    def ring_bell(self, *_):
        pass
    starts = ()


class Card(copy.Copies):
    def __init__(self, control):
        self.n, self.engine, self.v = Names, Memory(), {}
        self.irq = os.eventfd(0, os.EFD_NONBLOCK)
        self.set("IH_DOORBELL_RPTR", copy.BELL_ON | BELL)
        self.set("IH_RB_CNTL", copy.ON | RING | control)

    def note(self, *_):
        pass

    def set(self, name, value):
        self.v[Names.at[name]] = value
        self.copy_written(Names.at[name], value)

    def messages(self):
        return os.eventfd_read(self.irq) if select.select([self.irq], [], [], 0)[0] else 0


class Messages(unittest.TestCase):
    def test_what_the_driver_left_is_told_again(self):
        card = Card(copy.REARM)
        card.interrupt(1, 2)
        self.assertEqual(card.messages(), 1)
        card.interrupt(1, 2)  # while the driver looks at the first one
        self.assertEqual(card.messages(), 0)
        card.copy_bell(BELL * 4, STEP)
        self.assertEqual(card.messages(), 1)
        card.copy_bell(BELL * 4, 2 * STEP)
        self.assertEqual(card.messages(), 0)
        card.interrupt(1, 2)
        self.assertEqual(card.messages(), 1)

    def test_without_the_bit_each_entry_has_a_message(self):
        card = Card(0)
        card.interrupt(1, 2)
        card.interrupt(1, 2)
        self.assertEqual(card.messages(), 2)

    def test_a_driver_that_starts_anew_hears_the_next_one(self):
        card = Card(copy.REARM)
        card.interrupt(1, 2)
        card.messages()
        card.set("IH_RB_CNTL", RING)
        card.set("IH_RB_WPTR", 0)
        card.set("IH_RB_RPTR", 0)
        card.set("IH_RB_CNTL", copy.ON | RING | copy.REARM)
        self.assertEqual(card.messages(), 0)
        card.interrupt(1, 2)
        self.assertEqual(card.messages(), 1)


if __name__ == "__main__":
    unittest.main()
