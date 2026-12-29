"""Host checks for spinlock diagnostics interleaved with serial output."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import run

from run import guest_diagnostics


class GuestDiagnostics(unittest.TestCase):
    def test_interleaved_prefix(self):
        # report_wait can share the UART with a regular log writer.
        data = (b"[12!3!4!] SxPyIzN TIMEOUT lock=0x1234 cpu=1 owner=2 "
                b"last_sched=schedule/timer wait_ms=186 owner_changes=0 irq_on_entry=1\r\n")
        self.assertEqual(guest_diagnostics(data), [b"SPIN TIMEOUT"])

    def test_no_owner_and_trace_suffix(self):
        data = b"cpu=3 owner=NONE wait_ms=0 owner_changes=12 irq_on_entry=0 trace=net"
        self.assertEqual(guest_diagnostics(data), [b"SPIN TIMEOUT"])

    def test_preserve_exact_match_and_report_each_kind_once(self):
        self.assertEqual(guest_diagnostics(b"SPIN TIMEOUT"), [b"SPIN TIMEOUT"])
        data = b"SPIN TIMEOUT wait_ms=180 owner_changes=0 irq_on_entry=1\nPANIC\n"
        self.assertEqual(guest_diagnostics(data * 2), [b"PANIC", b"SPIN TIMEOUT"])

    def test_unrelated_or_incomplete_fields(self):
        for data in (b"TIMEOUT lock=0x1234 wait_ms=181",
                     b"wait_ms=1 owner_changes=0\nirq_on_entry=1",
                     b"wait_ms=1 owner_changes= irq_on_entry=1",
                     b"wait_ms=1 owner_changes=0 irq_on_entry=10",
                     b"wait_ms=1 owner_changes=0 irq_on_entry=2",
                     b"wait_ms=1 owner_changes=0 irq_on_entry=1.5",
                     b"other_wait_ms=1 owner_changes=0 irq_on_entry=1"):
            with self.subTest(data=data):
                self.assertEqual(guest_diagnostics(data), [])

    def test_completed_serial_log(self):
        spin = b"SPIN TIMEOUT"
        suffix = b"wait_ms=191 owner_changes=0 irq_on_entry=1"
        torn = b"[12!3!4!] SxPyIzN TIMEOUT lock=0x1234 " + suffix + b"\r\n"
        for early, late, expected in (
                (spin + b"\n", torn, [spin]),
                (torn, torn, [spin]),
                (b"", torn, [spin]),
                (b"", b"EXCEPTION: expected crash\n", []),
                (b"PANIC\n", b"EXCEPTION: expected crash\n" + spin, [b"PANIC", spin]),
                (spin, b"\n" + spin, [spin]),
                (b"SPIN TIME", b"OUT\r\n", [spin]),
                (b"broken prefix " + suffix[:13], suffix[13:], [spin]),
                (b"broken prefix " + suffix[:13], b"\n" + suffix[13:], [])):
            with self.subTest(early=early, late=late), tempfile.TemporaryDirectory() as work:
                def simulate(args, disk, reboot, name, log, swap_error_lba, built_image):
                    with run.serial_log(log) as target:
                        with open(target.removeprefix("file:"), "wb", buffering=0) as writer:
                            writer.write(early)
                            result = guest_diagnostics(early)
                            writer.write(late)
                    return result, []

                with patch.object(run, "_boot", simulate), patch("builtins.print") as report:
                    self.assertEqual(run.boot(None, Path(work) / "disk", False), expected)
                    report.assert_called_once_with(
                        f"install functional checks: 0 failed, diagnostics {expected!r}", flush=True)

    def test_late_spin_preserves_failures(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "reboot.log").write_bytes(b"SPIN TIMEOUT")
            with patch.object(run, "_boot", return_value=([b"PANIC"], ["missing marker"])):
                self.assertEqual(run.boot(None, folder / "disk", True),
                                 [b"PANIC", b"SPIN TIMEOUT", "reboot: missing marker"])
            (folder / "selfhost-boot.log").write_bytes(b"SPIN TIMEOUT")
            with patch.object(run, "_boot", return_value=([], [])), patch("builtins.print") as report:
                self.assertEqual(run.boot(None, folder / "disk", False, built_image=True),
                                 [b"SPIN TIMEOUT"])
                report.assert_not_called()


if __name__ == "__main__":
    unittest.main()
