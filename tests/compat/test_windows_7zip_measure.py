# SPDX-License-Identifier: MIT
"""Simulate list navigation and a two-launch receipt log without a VM."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from PIL import Image, ImageDraw

from windows_7zip_measure import results, selection, trial
from test_windows_7zip_start import launch_rows


class Measurement(unittest.TestCase):
    def navigation(self, rows):
        with tempfile.TemporaryDirectory() as tmp:
            guest = Mock(log=Path(tmp) / "verify.log")
            frames = iter(rows)

            def capture(tag):
                row = next(frames)
                frame = Image.new("RGB", (1024, 768), row if isinstance(row, str) else "white")
                if isinstance(row, int):
                    top = 325 + row * 23
                    ImageDraw.Draw(frame).rectangle((220, top, 300, top + 20), fill="blue")
                frame.save(guest.log.with_name(f"verify-{tag}.png"))

            guest.screenshot.side_effect = capture
            selection(guest, "first")
            self.assertEqual([x.args[0] for x in guest.key.call_args_list], ["down", "up", "down"])

    def test_round_trip(self):
        self.navigation([1, 0, 1])

    def test_unchanged_unrelated_or_unstable(self):
        for rows in ([1, 1, 1], [1, 2, 1], [1, 0, 0]):
            with self.subTest(rows=rows), self.assertRaises(RuntimeError):
                self.navigation(rows)

    def test_wrong_direction_or_whole_frame_flash(self):
        for rows in ([0, 1, 0], ["white", "black", "white"]):
            with self.subTest(rows=rows), self.assertRaises(RuntimeError):
                self.navigation(rows)

    def test_two_commands_and_split_exit(self):
        block = b"".join(launch_rows())
        prefix = b"setup\n"
        data = prefix + block + block + b"unrelated later output\n"
        pos = [len(prefix) + n * len(block) for n in range(3)]
        times = [(i, i * 10) for i in range(1, len(data) + 1)]
        measured = results(data, times, pos)
        self.assertEqual(measured["first_ns"], measured["reopen_ns"])
        for last in (pos[2] - 1, len(data)):
            with self.subTest(last=last), self.assertRaises(ValueError):
                results(data, times, pos[:2] + [last])
        with self.assertRaises(RuntimeError):
            results(data + b"SPIN TIMEOUT\n", times, pos)

    def test_functional_only_checks_both_starts_without_receipts(self):
        block = b"".join(launch_rows())
        data = b"setup\n" + block * 2
        pos = [6, 6 + len(block), len(data)]
        self.assertEqual(results(data, None, pos), {"functional_only": True})
        with self.assertRaises(ValueError):
            results(data, [], pos)
        for start in pos[:2]:
            bad = data[:start] + data[start:].replace(b"632x449", b"632x448", 1)
            with self.subTest(start=start), self.assertRaises(ValueError):
                results(bad, None, pos)

    def test_consumes_three_exit_line_endings(self):
        guest = Mock()
        guest.command.return_value = b"wxe run: process 12 exited with 0\n"
        positions = iter([100, 800, 1700])

        def newline(pattern, timeout):
            self.assertEqual(pattern, rb"\n")
            guest.offset = next(positions)

        guest.wait.side_effect = newline
        with patch("windows_7zip_measure.close_manager") as close:
            self.assertEqual(trial(guest), [100, 800, 1700])
            self.assertEqual([x.args[1] for x in close.call_args_list], ["first", "reopen"])
            self.assertTrue(all(x.kwargs["exercise"] == selection for x in close.call_args_list))
