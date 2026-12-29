"""Host checks for spinlock diagnostics interleaved with serial output."""
import unittest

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


if __name__ == "__main__":
    unittest.main()
