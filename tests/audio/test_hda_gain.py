# SPDX-License-Identifier: MIT
"""Attribute gain reads after the last HDA playback stop to audiomon."""
import unittest
from unittest import mock

from hda_gain import check_menu, idle_reader


GAIN = 0x004b2000
SPAWN = b"[3758] spawn: '/System/audiomon' -> T22083 (flat, 2076 pages, entry=0x8000000)"


def read(slot, tid=22083):
    return f"[{4000 + slot}] HDA gain read T{tid} slot={slot}".encode()


def log(*lines):
    return b"\r\n".join(lines) + b"\r\n"


class IdleReaderTest(unittest.TestCase):
    def test_only_tail_slots_belong_to_audiomon(self):
        data = log(SPAWN, read(60, 99), read(62, 17), read(63),
                   b"[4064] unrelated output", read(64), read(65))
        self.assertEqual(idle_reader(data, 65, [GAIN] * 3), 22083)

    def test_first_and_last_possible_slot_pairs(self):
        for end in (2, 255):
            with self.subTest(end=end):
                data = log(SPAWN.replace(b"T22083", b"T76"), read(end - 1, 76), read(end, 76))
                self.assertEqual(idle_reader(data, end, [GAIN, GAIN]), 76)

    def test_count_must_fit_the_ring_and_cover_the_tail(self):
        for count in (-1, 0, 1, 256, 257):
            data = log(SPAWN, read(count - 1), read(count))
            with self.subTest(count=count), self.assertRaises(ValueError):
                idle_reader(data, count, [GAIN, GAIN])

    def test_short_or_mixed_tail(self):
        data = log(SPAWN, read(63), read(64))
        for tail in ([], [GAIN], [0x004b2001, GAIN], [GAIN, 0x001f000f]):
            with self.subTest(tail=tail), self.assertRaises(ValueError):
                idle_reader(data, 64, tail)

    def test_unique_spawn_precedes_all_tail_reads(self):
        for data in (
            log(read(63), read(64)),
            log(SPAWN.replace(b"audiomon", b"audiomon-helper"), read(63), read(64)),
            log(SPAWN, SPAWN, read(63), read(64)),
            log(SPAWN, read(63), read(64), SPAWN.replace(b"T22083", b"T86")),
            log(read(63), SPAWN, read(64)),
        ):
            with self.subTest(data=data), self.assertRaises(ValueError):
                idle_reader(data, 64, [GAIN, GAIN])

    def test_exactly_one_read_per_slot_in_order_by_the_same_tid(self):
        for reads in (
            [read(64)],
            [read(63)],
            [read(62), read(63)],
            [read(64), read(63)],
            [read(63), read(63), read(64)],
            [read(63, 91), read(63), read(64)],
            [read(63), read(64, 220830)],
            [read(63, 91), read(64, 91)],
        ):
            with self.subTest(reads=reads), self.assertRaises(ValueError):
                idle_reader(log(SPAWN, *reads), 64, [GAIN, GAIN])


class MenuTest(unittest.TestCase):
    def observe(self, opened=2, leak=None):
        guest, mouse = mock.Mock(), mock.Mock()
        entries = [SPAWN, read(60), read(61)]
        guest.log.read_bytes.side_effect = lambda: log(*entries)

        def advance(seconds):
            entries.append(b"unrelated guest activity")
            if mouse.call_count == 1:
                entries.extend(read(62 + i) for i in range(opened))
            elif seconds == 4 and mouse.call_count == leak:
                entries.append(read(62 if leak == 0 else 62 + opened))

        with mock.patch("time.sleep", side_effect=advance) as sleep:
            check_menu(guest, mouse)
        click = mock.call((946, 12), "left-down", "left-up")
        self.assertEqual(mouse.call_args_list, [click, click])
        self.assertEqual(sleep.call_args_list, [mock.call(t) for t in (4, 1.5, 1, 4)])
        self.assertEqual(guest.screenshot.call_args_list,
                         [mock.call("gain-open"), mock.call("gain-closed")])

    def test_quiet_before_and_after_open_menu(self):
        self.observe()

    def test_open_menu_requires_two_new_reads(self):
        for count in (0, 1):
            with self.subTest(count=count), self.assertRaisesRegex(ValueError, "open sound menu"):
                self.observe(opened=count)

    def test_read_in_either_closed_interval_is_rejected(self):
        for clicks in (0, 2):
            with self.subTest(clicks=clicks), self.assertRaisesRegex(ValueError, "menu closed"):
                self.observe(leak=clicks)


if __name__ == "__main__":
    unittest.main()
