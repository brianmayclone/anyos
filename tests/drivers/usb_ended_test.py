# SPDX-License-Identifier: MIT
"""Replay xHCI stick selection without a guest or physical media."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import usb_ended

CARD = (b"[9] vfs: /Volumes/disk10 has Fat32\n"
        b"[10] [auto-mount] sdk -> /Volumes/disk10 (3)\n")
STICK = (b"[11] [blockdev] registered: id=4 disk=12 part=None start=0 size=393216\n"
         b"[12] vfs: /Volumes/disk12 has Fat32\n"
         b"[13] [auto-mount] sdm -> /Volumes/disk12 (4)\n"
         b"[14] USB Storage: registered as disk 12 (hd12) controller=Xhci protocol=0x50\n")
REMOVED = b"[15] USB Storage: disk 12 (hd12) removed\n"


class StickTest(unittest.TestCase):
    def run_stick(self, data, *, remove=False):
        with tempfile.TemporaryDirectory() as work, patch.object(usb_ended, "cut_off") as cut:
            log = Path(work) / "guest.serial"
            log.write_bytes(data)
            guest = Mock()

            def command(*args, **kwargs):
                if remove:
                    log.write_bytes(data + REMOVED)
                return b"12582912 bytes"

            guest.command.side_effect = command
            try:
                self.assertTrue(usb_ended.stick(Mock(rounds=1), guest, log))
            except ValueError:
                if not remove:
                    cut.assert_not_called()
                    guest.command.assert_not_called()
                else:
                    self.assertEqual(cut.call_count, 1)
                raise
            copies = [call.args[1] for call in cut.call_args_list]
            copies += [call.args[0] for call in guest.command.call_args_list if call.args[0] != "sync"]
            self.assertEqual(len(copies), 4)
            for copy in copies:
                self.assertIn("if=/Volumes/disk12/BIG.BIN ", copy)
                self.assertNotIn("/Volumes/disk10", copy)

    def test_sd_mount_before_usb(self):
        self.run_stick(CARD + STICK)

    def test_reject_wrong_or_stale_media(self):
        for bad in (b"", STICK * 2, STICK + REMOVED, STICK.replace(b"Fat32", b"Fat16"),
                    STICK.replace(b"393216", b"3932160"), STICK.replace(b"id=4", b"id=3"),
                    STICK.replace(b"start=0", b"start=1"), STICK.replace(b"hd12", b"hd13")):
            with self.subTest(data=bad), self.assertRaises(ValueError):
                self.run_stick(CARD + bad)

    def test_removal_stops_retry(self):
        with tempfile.TemporaryDirectory() as work, patch.object(usb_ended.time, "sleep"):
            log = Path(work) / "guest.serial"
            log.write_bytes(STICK)
            guest = Mock()

            def miss(command):
                self.assertEqual(command, "killall dd")
                log.write_bytes(STICK + REMOVED)
                return b"not running"

            guest.command.side_effect = miss
            with self.assertRaises(ValueError):
                usb_ended.stick(Mock(rounds=1), guest, log)
            guest.enter.assert_called_once()

    def test_removed_after_read_blocks_write(self):
        with self.assertRaises(ValueError):
            self.run_stick(STICK, remove=True)


if __name__ == "__main__":
    unittest.main()
