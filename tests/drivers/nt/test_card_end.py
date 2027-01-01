#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""No VM ends while a driver works with its card. Needs no VM."""
from pathlib import Path
import tempfile
import time
import types
import unittest

import card
import card_stop

LOADED = b"NT driver x: loaded at 0xfffff80000001000\n"
FAULT = b"NT driver: exception in driver code, device stopped\n"
LATE = b"NT display: stopped, the driver did not start in time\n"
STARTED = card.STARTED + b"1 picture\n"
NO_PICTURE = b"NT display: no picture from the card\n"
STOPPED = card_stop.STOPPED + b"0x0\n"


class Guest:
    def __init__(self, folder, text):
        self.log, self.process, self.stops = Path(folder) / "log", self, []
        self.log.write_bytes(text)

    def poll(self):
        return None

    def add(self, text):
        with self.log.open("ab") as log:
            log.write(text)

    def command(self, *_, **__):
        raise RuntimeError("the keyboard does not answer")


class End(unittest.TestCase):
    def run_it(self, text, restarts=0, clean=True, monitor=False):
        def stop(guest, turn):
            guest.stops.append(turn)
            if clean:
                guest.add(STOPPED)
            return clean, "stopped" if clean else "NOT STOPPED"

        args = types.SimpleNamespace(restarts=restarts, stay=0, work=False, monitor=monitor)
        with tempfile.TemporaryDirectory() as folder:
            guest = Guest(folder, text)
            return card.restarts(guest, args, time.monotonic() + .5, stop, .5), guest.stops

    def test_a_card_without_a_right_picture_is_stopped(self):
        said, stops = self.run_it(STARTED + NO_PICTURE)
        self.assertEqual(stops, [1])
        self.assertIn("no right pictures", said[0])

    def test_a_card_that_says_nothing_more_is_stopped(self):
        self.assertEqual(self.run_it(STARTED)[1], [1])

    def test_a_driver_that_has_not_started_gets_no_stop(self):
        self.assertEqual(self.run_it(LOADED + b"NT driver x: starting the device failed with 0xc0000001\n")[1], [])

    def test_a_driver_in_the_middle_of_its_start_is_reported(self):
        said, stops = self.run_it(LOADED + b"NT driver: exception\n")
        self.assertEqual(stops, [])
        self.assertIn("still started", said[-1])

    def test_a_start_that_the_kernel_ended(self):
        said, stops = self.run_it(LOADED + LATE)
        self.assertEqual(stops, [])
        self.assertNotIn("still started", said[-1])

    def test_a_right_run_is_stopped_once(self):
        said, stops = self.run_it(STARTED + card.DRAWN)
        self.assertEqual((said[-1], stops), ("RESTART PASS", [1]))

    def test_failed_monitor_handover_still_stops_the_driver(self):
        text = STARTED + card.DRAWN + b"\nNT display: no test picture, refused\n"
        said, stops = self.run_it(text, monitor=True)
        self.assertEqual(stops, [1])
        self.assertNotIn("RESTART PASS", said)

    def test_a_failed_stop_is_not_tried_again(self):
        said, stops = self.run_it(STARTED + card.DRAWN, clean=False)
        self.assertEqual(stops, [1])
        self.assertNotIn("RESTART PASS", said)

    def test_an_error_between_two_starts(self):
        said, stops = self.run_it(STARTED + card.DRAWN, restarts=1)
        self.assertEqual(stops, [1])
        self.assertIn("RESTART FAIL", said[-1])

    def test_the_vm_goes_on_while_the_card_is_in_use(self):
        self.assertTrue(card.in_use(STARTED))
        self.assertTrue(card.in_use(STARTED + STOPPED + STARTED))
        self.assertTrue(card.in_use(LOADED))
        self.assertTrue(card.in_use(LOADED + STARTED + STOPPED + LOADED))
        for over in (b"", LOADED + LATE, LOADED + FAULT, STARTED + STOPPED, STARTED + card_stop.CUT_OFF, STARTED + b"PANIC"):
            self.assertFalse(card.in_use(over), over)


if __name__ == "__main__":
    unittest.main()
