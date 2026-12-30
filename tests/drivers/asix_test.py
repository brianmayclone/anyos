# SPDX-License-Identifier: MIT
"""Echo diagnostics for the private USB redirection fixture."""
import unittest

from asix import EchoTrace, echo, ip_packet


class TraceTest(unittest.TestCase):
    def test_first_gap_not_last_reply(self):
        trace = EchoTrace(4096)
        replies = set(range(96)) - {89, 91}
        self.assertIn("89: not seen", trace.report(replies))
        seq = trace.record(ip_packet(1, echo(8, 89)), 8)
        self.assertIn("89: queued", trace.report(replies))
        trace.sent(seq, 735)
        self.assertIn("89: last USB IN fragment sent (token 735)", trace.report(replies))
        trace.record(ip_packet(1, echo(0, 89)), 0)
        self.assertIn("89: reply decoded", trace.report(replies))
        replies.add(89)
        self.assertIn("91: not seen", trace.report(replies))

    def test_ignore_unrelated_frames(self):
        trace = EchoTrace(256)
        frame = ip_packet(1, echo(8, 42))
        for other in (frame[:41], ip_packet(17, echo(8, 42)), ip_packet(1, echo(0, 42)),
                      ip_packet(1, echo(8, 256)), frame[:38] + bytes(2) + frame[40:]):
            self.assertIsNone(trace.record(other, 8))
        trace.sent(None, 1)
        self.assertFalse(trace.stages)

    def test_all_replies(self):
        trace = EchoTrace(2)
        for seq in range(2):
            trace.record(ip_packet(1, echo(0, seq)), 0)
        self.assertEqual(trace.report({0, 1}), "2 replies decoded")


if __name__ == "__main__":
    unittest.main()
