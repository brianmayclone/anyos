# SPDX-License-Identifier: MIT
"""Plan validation and evidence collection without booting a guest."""
import json
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

from windows_start_series import DRIVE, load_plan, observe


class FakeGuest:
    def __init__(self, out, events):
        self.log = out / "serial.log"
        self.log.write_bytes(b"wxe: offline runtime ready\nSTARTCHECK end stale 1\n")
        self.events = iter(events)
        self.now = 0
        self.pictures = []
        self.commands = []

    def open_terminal(self):
        self.commands.append("terminal")

    def enter(self, command):
        self.commands.append(command)

    def wait(self, pattern, seconds):
        data = self.log.read_bytes()[self.offset:]
        if not re.search(pattern, data):
            event = next(self.events, None)
            if event is None:
                self.now += seconds
                raise TimeoutError
            with self.log.open("ab") as stream:
                stream.write(event)
            data += event
        end = re.search(pattern, data).end()
        self.offset += end
        return data[:end]

    def screenshot(self, name):
        self.pictures.append(name)


class StartSeries(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.out = Path(folder.name)
        self.plan = self.out / "plan.json"

    def load(self, steps, files=()):
        self.plan.write_text(json.dumps({"files": files, "steps": steps}))
        return load_plan(self.plan)

    def test_relative_sources_and_step_order(self):
        source = self.out / "setup.exe"
        source.touch()
        files, steps = self.load([["install-1", 1, "run C:/setup.exe /S"],
                                  ["app_2", 3600, "run -- C:/My App/app.exe"]],
                                 [["setup.exe", "setup.exe"]])
        self.assertEqual(files, [(source.resolve(), DRIVE + "setup.exe")])
        self.assertEqual(list(steps.items()), [("install-1", (1, "run C:/setup.exe /S")),
                                              ("app_2", (3600, "run -- C:/My App/app.exe"))])

    def test_destination_must_stay_under_drive_c(self):
        for dest in ("", "/root", "dir/../app", "./app", "dir//app", r"dir\app"):
            with self.subTest(dest=dest), self.assertRaises(ValueError):
                self.load([["app", 1, "run app"]], [["plan.json", dest]])

    def test_invalid_steps(self):
        step = ["app", 5, "run app"]
        for steps in ([], [step, step], [["../app", 1, "run"]], [["x" * 65, 1, "run"]]):
            with self.subTest(steps=steps), self.assertRaises(ValueError):
                self.load(steps)
        for seconds in (True, 1.5, 0, 3601):
            with self.subTest(seconds=seconds), self.assertRaises(ValueError):
                self.load([["app", seconds, "run"]])
        for command in ("", "run\tapp", "run\napp", "run\rapp", "run\0app"):
            with self.subTest(command=command), self.assertRaises(ValueError):
                self.load([["app", 5, command]])

    def collect(self, names, *events):
        guest = FakeGuest(self.out, events)
        with patch("windows_start_series.time.monotonic", lambda: guest.now):
            observe(guest, {name: (10, "run app") for name in names}, self.out)
        return guest

    def test_steps_keep_separate_log_bytes_and_status(self):
        guest = self.collect(["first", "second", "third"],
                             b"STARTCHECK begin first\r\n\xff\nSTARTCHECK end first 42\r\n"
                             b"STARTCHECK begin second\n", None, None, None,
                             b"busy\nSTARTCHECK end second timeout\n"
                             b"STARTCHECK begin third\nSTARTCHECK end third error\n")
        self.assertEqual(guest.commands, ["startwatch"])
        self.assertEqual(guest.pictures, ["second-1"])
        self.assertEqual((self.out / "results.tsv").read_text(),
                         "first\t42\nsecond\ttimeout\nthird\terror\n")
        self.assertEqual((self.out / "step-first.log").read_bytes(), b"\xff\nSTARTCHECK end first 42\r\n")
        self.assertEqual((self.out / "step-second.log").read_bytes(), b"busy\nSTARTCHECK end second timeout\n")

    def test_unplanned_marker(self):
        with self.assertRaises(ValueError):
            self.collect(["app"], b"STARTCHECK begin other\n")

    def test_end_without_begin(self):
        with self.assertRaisesRegex(RuntimeError, "app"):
            self.collect(["app"], b"STARTCHECK end app 0\n")
        self.assertFalse((self.out / "step-app.log").exists())

    def test_missing_end_expires(self):
        with self.assertRaisesRegex(RuntimeError, "app"):
            self.collect(["app"], b"STARTCHECK begin app\n")


if __name__ == "__main__":
    unittest.main()
