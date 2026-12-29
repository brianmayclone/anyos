"""Offline checks for callback log completeness and marker detection."""
import unittest

from return_log import MARKER, check_form_log, check_return_log

START = b"[surf +0ms @101ms] [surf] starting...\r\n"
FIRST = b"[surf +1ms @102ms] [surf] nav done: tab=0 status=200 bytes=15 gen=1\r\n"
SECOND = b"[surf +2ms @103ms] [surf] nav done: tab=0 status=503 bytes=0 gen=2\r\n"
LOG = START + FIRST + SECOND


class ReturnLogTests(unittest.TestCase):
    def test_complete(self):
        check_return_log(b"boot\x00\n" + START + FIRST + b"other output\n" + SECOND, (200, 503))

    def test_missing_or_repeated_evidence(self):
        for log in (b"", START, FIRST + SECOND, FIRST + START + SECOND,
                    START + LOG, START + SECOND, LOG[:-8], LOG + SECOND):
            with self.subTest(length=len(log)), self.assertRaises(AssertionError):
                check_return_log(log, (200, 503))

    def test_same_count_with_wrong_navigation(self):
        for log in (LOG.replace(b"gen=2", b"gen=1"), LOG.replace(b"503", b"200"),
                    LOG.replace(b"tab=0", b"tab=1"), START + SECOND + FIRST):
            with self.assertRaises(AssertionError):
                check_return_log(log, (200, 503))

    def test_marker_anywhere_without_echoing_it(self):
        for marker in (MARKER, MARKER.lower(), "%53" + MARKER[1:]):
            for log in (marker.encode() + b"\n" + LOG, LOG + marker.encode()):
                with self.assertRaisesRegex(AssertionError, "marker") as error:
                    check_return_log(log, (200, 503))
                self.assertNotIn(marker, str(error.exception))


class FormLogTests(unittest.TestCase):
    def test_each_form_has_its_own_phase_and_event(self):
        state = b"[surf +3ms @104ms] [surf] state: tab=0 reason=retained_response phase=interactive loading=false pending_css=0\n"
        first = b"[surf-js] form-history-event /first\n"
        second = b"[surf-js] form-history-event /second\n"
        refusal = b"[surf +4ms @105ms] [surf] state: tab=0 reason=http_error_view phase=failed loading=false pending_css=0\n"

        def sequence(a, b):
            log = START
            for n, status in enumerate((200, 503, 503, 200, 502, 502, 200), 1):
                log += b"[surf +1ms @102ms] [surf] nav done: tab=0 status=%d bytes=0 gen=%d\n" % (status, n)
                log += {2: a, 3: refusal, 5: b, 6: refusal}.get(n, b"")
            return log
        check_form_log(sequence(state + first, state + second))
        with self.assertRaises(AssertionError):
            check_form_log(sequence(state + first, state + second).replace(refusal, b"", 1))
        for bad in (state.replace(b"interactive", b"fetching_document") + first,
                    state.replace(b"false", b"true") + first, first + state,
                    state + second, state + first + first, first, state):
            with self.assertRaises(AssertionError):
                check_form_log(sequence(bad, state + second))
        with self.assertRaises(AssertionError):
            check_form_log(sequence(state + first + state + second, b""))


if __name__ == "__main__":
    unittest.main()
