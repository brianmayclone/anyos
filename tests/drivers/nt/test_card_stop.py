# SPDX-License-Identifier: MIT
"""python3 tests/drivers/nt/test_card_stop.py"""
from pathlib import Path
import tempfile
import unittest

import card_stop

SPAWN = b"[9] spawn: '/System/bin/live_start' -> T50 (flat, 2066 pages, entry=0x8000000)\n"
OLD = b"[8] lxe exit: tid=40 parent=7 code=1 waiter=0 children_killed=0\n"
END = b"[9] lxe exit: tid=50 parent=7 code=%d waiter=0 children_killed=0\n"
DONE = card_stop.STOPPED + b"0x0\n"


class Guest:
    """`later`: what the log gets, each after so many seconds"""
    def __init__(self, folder, later):
        self.log, self.now, self.pictures = Path(folder) / "log", 0, []
        self.log.write_bytes(b"PROBE FAIL\n")
        self.later, self.process = list(later), self
        self.typed, self.times, self.keys = None, 0, []

    def poll(self):
        return None

    def key(self, key):
        self.keys.append(key)

    def enter(self, command):
        self.typed = command
        self.times += 1

    def screenshot(self, name):
        self.pictures.append(name)

    def sleep(self, seconds):
        self.now += seconds
        while self.later and self.later[0][0] <= self.now:
            with self.log.open("ab") as log:
                log.write(self.later.pop(0)[1])


class Stop(unittest.TestCase):
    def run_it(self, *later):
        with tempfile.TemporaryDirectory() as folder:
            guest = Guest(folder, later)
            clean, how = card_stop.stop(guest, 1, clock=lambda: guest.now, sleep=guest.sleep)
            self.assertEqual(guest.typed, card_stop.COMMAND)
            return clean, how, guest

    def test_the_exit_of_the_program_before_does_not_count(self):
        clean, how, guest = self.run_it((.2, OLD), (4, SPAWN), (10, DONE), (11, END % 0))
        self.assertTrue(clean, how)
        self.assertGreater(guest.now, 10.9)

    def test_a_driver_that_says_nothing_gets_all_the_time(self):
        clean, how, guest = self.run_it((.2, OLD), (4, SPAWN), (5, END % 1))
        self.assertFalse(clean)
        self.assertGreaterEqual(guest.now, card_stop.PATIENCE)
        self.assertEqual(guest.pictures, ["not-stopped"])
        self.assertIn("the command gave 1, no word", how)

    def test_a_driver_is_replaced_also_after_a_cut(self):
        draws, cut = b"draws\n", card_stop.CUT_OFF + b"\n"
        leaves, rest = b"[10000] NT display: 1 cards stop before the computer does\n", b"[%d] NT display: all cards are at rest\n"
        good = [(1, draws), (9, SPAWN), (50, cut), (51, END % 0), (60, draws), (80, leaves), (85, rest % 14100)]
        for later, right in [(good, True), ([(1, draws), (9, SPAWN), (10, DONE), (11, END % 0), *good[4:]], True),
                             (good[1:], False), (good[:4] + good[5:], False), (good[:6], False),
                             (good[:6] + [(85, rest % 30000)], False), (good[:2] + good[4:], False)]:
            with tempfile.TemporaryDirectory() as folder:
                guest = Guest(folder, later)
                guest.command = lambda line, limit, expected_status: self.assertNotIn("stop", line)
                said = card_stop.replaced(guest, b"draws", 2, clock=lambda: guest.now, sleep=guest.sleep)
                self.assertEqual(said[-1] == "REPLACE PASS", right, said)
                self.assertEqual(any("FAIL" in line for line in said), not right, said)

    def test_a_driver_is_replaced_several_times(self):
        draws, cut = b"draws\n", card_stop.CUT_OFF + b"\n"
        end = [(75, b"[10000] NT display: 1 cards stop before the computer does\n"), (76, b"[10020] NT display: all cards are at rest\n")]
        first = [(1, draws), (9, SPAWN), (20, cut), (21, END % 0), (30, draws)]
        for second, right in [([(45, SPAWN), (50, DONE), (51, END % 0), (60, draws)], True),
                              ([(45, SPAWN), (50, DONE), (51, END % 0)], False), ([(45, SPAWN), (51, END % 1)], False)]:
            with tempfile.TemporaryDirectory() as folder:
                guest = Guest(folder, first + second + end)
                guest.command = lambda line, limit, expected_status: None
                said = card_stop.replaced(guest, b"draws", 2, 2, patience=35, clock=lambda: guest.now, sleep=guest.sleep)
                self.assertEqual(said[-1] == "REPLACE PASS", right, said)

    def test_the_guard_is_no_usual_stop(self):
        clean, how, guest = self.run_it((60, DONE), (61, b"stopped: true\n"))
        self.assertFalse(clean)
        self.assertIn("NOT STOPPED by the command, which never ran, but by the guard", how)
        self.assertEqual(guest.times, card_stop.TRIES)
        self.assertLess(guest.now, 62)

    def test_a_command_without_its_first_letter_is_typed_again(self):
        # As it was on a real card: the window of the program before still had the keyboard.
        lost = b"[9] sys_spawn: FAILED path='/System/bin/ive_start': Failed to read program file\n"
        clean, how, guest = self.run_it((3, lost), (6, SPAWN), (8, DONE), (9, END % 0))
        self.assertTrue(clean, how)
        self.assertEqual(guest.times, 2)
        self.assertEqual(guest.keys, ["ctrl-f1", "ctrl-f1", "ctrl-c"])
        self.assertLess(guest.now, 10)

    def test_a_command_that_runs_is_typed_once(self):
        clean, how, guest = self.run_it((4, SPAWN), (40, DONE), (41, END % 0))
        self.assertTrue(clean, how)
        self.assertEqual(guest.times, 1)

    def test_cut_off_is_not_stopped(self):
        clean, how, guest = self.run_it((4, SPAWN), (45, card_stop.CUT_OFF + b"\n"), (46, END % 0))
        self.assertFalse(clean)
        self.assertIn("cut off", how)
        self.assertLess(guest.now, 47)

    def test_an_error_of_the_driver(self):
        clean, how, _ = self.run_it((4, SPAWN), (5, card_stop.STOPPED + b"0xc0000001\n"), (6, END % 0))
        self.assertFalse(clean)
        self.assertIn("with an error", how)


class Late(unittest.TestCase):
    PASS = b"PROBE PASS\r\n"
    REFUSED = b"[9] NT display: T21 D3DKMTEscape 0xc00002b6\n"

    def test_a_pass_while_the_card_is_there_counts(self):
        text = b"[1] NT display: T21 D3DKMTEscape 0xc000000d\n" + self.PASS
        self.assertFalse(card_stop.too_late(text + SPAWN + self.REFUSED + DONE, len(text)))
        self.assertFalse(card_stop.too_late(b"PROBE FAIL loading (1)\n"))

    def test_a_pass_after_the_card_has_gone_does_not(self):
        # As it was on a real card: the program hung, and the stop let it go on.
        self.assertTrue(card_stop.too_late(SPAWN + self.REFUSED + self.PASS + DONE))
        self.assertTrue(card_stop.too_late(DONE + self.PASS))
        self.assertTrue(card_stop.too_late(card_stop.CUT_OFF + b"\n" + self.PASS))

    def test_a_pass_after_the_stop_was_asked_for_does_not(self):
        self.assertTrue(card_stop.too_late(SPAWN + self.PASS, len(SPAWN)))

    def test_a_pass_after_a_loss_does_not(self):
        self.assertTrue(card_stop.too_late(b"PROBE PASS after a loss\n"))


if __name__ == "__main__":
    unittest.main()
