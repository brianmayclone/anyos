"""Host checks for the battery removal log reader."""
import unittest

from meter import verify_removal


def removal_log(minutes):
    lines = []
    for minute in minutes:
        for slot, charge in enumerate([40000, 30000] if minute < 2 else [40000]):
            lines.append(f"[{minute * 60000}] [ACPI] battery {slot}: {charge} of 45000 mWh, "
                         "50000 when new, uses ? mW at 11000 mV")
    lines.append("[420000] [ACPI] battery: 0 mW on average since mains power ended")
    return "\n".join(lines).encode()


class RemovalLog(unittest.TestCase):
    def test_complete_minutes(self):
        verify_removal(removal_log(range(8)))

    def test_bad_intervals_with_enough_samples(self):
        for minutes in ([0, 1, 2, 3, 3, 5, 6, 7], [0, 1, 2, 4, 5, 6, 7, 7]):
            with self.subTest(minutes=minutes):
                with self.assertRaisesRegex(RuntimeError, "missing or extra sample"):
                    verify_removal(removal_log(minutes))


if __name__ == "__main__":
    unittest.main()
