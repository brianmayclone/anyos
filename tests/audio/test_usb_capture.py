# SPDX-License-Identifier: MIT
"""Host checks for synthetic USB microphone capture summaries."""
import unittest

from usb_capture import verify_result, verify_stopped


STOP = b"MIC denied or stopped\r\n"


def summary(size, rising, after="None"):
    return f"MIC bytes={size} rising={rising} after={after}\r\n".encode()


class UsbCaptureTest(unittest.TestCase):
    def test_denial_requires_zero_bytes_and_edges(self):
        self.assertIsNone(verify_result(STOP + summary(0, 0), False))
        for size, rising in [(4, 0), (0, 1), (192000, 999)]:
            with self.subTest(size=size, rising=rising), self.assertRaises(ValueError):
                verify_result(STOP + summary(size, rising), False)

    def test_allowed_capture_accepts_limits_and_two_periods_of_error(self):
        for size, rising in [(19200, 100), (192000, 999), (1919996, 10000),
                             (192000, 998), (192000, 1002)]:
            data = b"probe started\r\n" + STOP + summary(size, rising)
            with self.subTest(size=size, rising=rising):
                self.assertIsNone(verify_result(data, True))

    def test_bad_duration_alignment_or_frequency(self):
        for size, rising in [(0, 0), (19196, 100), (1920000, 10000),
                             (192002, 1000), (192004, 998), (191996, 1002)]:
            with self.subTest(size=size, rising=rising), self.assertRaises(ValueError):
                verify_result(STOP + summary(size, rising), True)

    def test_exactly_one_stop_then_one_summary(self):
        for allowed, result in [(False, summary(0, 0)), (True, summary(192000, 999))]:
            for data in (b"", STOP, result, result + STOP, STOP + STOP + result,
                         STOP + result + STOP, STOP + result + result):
                with self.subTest(allowed=allowed, data=data), self.assertRaises(ValueError):
                    verify_result(data, allowed)

    def test_capture_must_be_closed(self):
        for allowed, size, rising in [(False, 0, 0), (True, 192000, 999)]:
            for after in ("Some(1)", "NoneX", ""):
                with self.subTest(allowed=allowed, after=after), self.assertRaises(ValueError):
                    verify_result(STOP + summary(size, rising, after), allowed)


class UsbStopTest(unittest.TestCase):
    trace = (b"alternate 1 packets 0\nstart packets 0\n"
             b"stop packets 2947\nalternate 0 packets 2947\n")

    def test_one_complete_capture(self):
        self.assertIsNone(verify_stopped(self.trace))
        self.assertIsNone(verify_stopped(self.trace.replace(b"2947", b"1")))

    def test_positive_matching_packet_counts(self):
        for bad in (self.trace.replace(b"2947", b"0"),
                    self.trace.replace(b"2947", b"-1"),
                    self.trace.replace(b"2947", b"2946", 1),
                    self.trace.replace(b"alternate 1 packets 0", b"alternate 1 packets 1"),
                    self.trace.replace(b"start packets 0", b"start packets 1")):
            with self.subTest(trace=bad), self.assertRaises(ValueError):
                verify_stopped(bad)

    def test_all_steps_required_in_order(self):
        lines = self.trace.splitlines(keepends=True)
        for i in range(len(lines)):
            with self.subTest(missing=i), self.assertRaises(ValueError):
                verify_stopped(b"".join(lines[:i] + lines[i + 1:]))
        for i in range(len(lines) - 1):
            swapped = lines.copy()
            swapped[i], swapped[i + 1] = swapped[i + 1], swapped[i]
            with self.subTest(swapped=i), self.assertRaises(ValueError):
                verify_stopped(b"".join(swapped))

    def test_no_restart_or_extra_lines(self):
        for bad in (self.trace + b"start packets 2947\n",
                    self.trace + self.trace,
                    self.trace.replace(b"stop packets", b"start packets 0\nstop packets"),
                    b"fixture disconnected\n" + self.trace,
                    self.trace + b"\n"):
            with self.subTest(trace=bad), self.assertRaises(ValueError):
                verify_stopped(bad)

    def test_exact_lf_termination(self):
        for bad in (b"", self.trace[:-1], self.trace.replace(b"\n", b"\r\n")):
            with self.subTest(trace=bad), self.assertRaises(ValueError):
                verify_stopped(bad)


if __name__ == "__main__":
    unittest.main()
