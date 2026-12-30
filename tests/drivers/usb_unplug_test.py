# SPDX-License-Identifier: MIT
"""Replay guest events without starting a virtual machine."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import usb_unplug

ERROR = b"dd: write error\n"
EXIT = b"lxe exit: tid=10 parent=2 code=1 waiter=0\n"
REMOVED = b"USB Storage: disk 1 (hd1) removed\n"


class CopyTest(unittest.TestCase):
    def replay(self, events, early=b"", partial=True):
        with tempfile.TemporaryDirectory() as work:
            log = Path(work) / "guest.log"
            log.write_bytes(REMOVED + ERROR + EXIT)
            guest = Mock(log=log, done=rb"lxe exit: tid=\d+ parent=2 code=0 ")

            def append(data):
                with log.open("ab") as stream:
                    stream.write(data)

            def wait(pattern, timeout):
                self.assertRegex(log.read_bytes()[guest.offset:], pattern)
                guest.offset = log.stat().st_size

            guest.enter.side_effect = lambda command: append(early)
            guest.send.side_effect = lambda command: append(events)
            guest.wait.side_effect = wait
            with patch.object(usb_unplug, "partial_copy", side_effect=[True, partial]):
                try:
                    usb_unplug.interrupt_copy(guest, None, 1)
                finally:
                    if early:
                        guest.send.assert_not_called()
                    else:
                        guest.send.assert_called_once_with("device_del old")

    def test_removal_before_or_after_exit(self):
        self.replay(REMOVED + ERROR + EXIT)
        self.replay(ERROR + EXIT + REMOVED)

    def test_inconsistent_events(self):
        for events in (EXIT + REMOVED, REMOVED + ERROR + EXIT.replace(b"code=1", b"code=0"),
                       ERROR + EXIT + REMOVED.replace(b"1", b"2"),
                       ERROR + EXIT + EXIT + REMOVED, REMOVED + EXIT + ERROR):
            with self.subTest(events=events), self.assertRaises((RuntimeError, ValueError)):
                self.replay(events)

    def test_no_unplug_after_failure_or_exit(self):
        for early in (REMOVED, EXIT, ERROR):
            with self.subTest(early=early), self.assertRaises(RuntimeError):
                self.replay(REMOVED + ERROR + EXIT, early=early)

    def test_copy_must_still_be_partial(self):
        with self.assertRaises(RuntimeError):
            self.replay(REMOVED + ERROR + EXIT, partial=False)


if __name__ == "__main__":
    unittest.main()
