# SPDX-License-Identifier: MIT
"""Echo diagnostics for the private USB redirection fixture."""
import unittest
from struct import pack, unpack_from
from unittest.mock import Mock, patch

from asix import Cable, DelayedReceive, EchoTrace, Peer, echo, ip_packet, packet, unpack_ax88772


class DelayTest(unittest.TestCase):
    def test_only_first_echo_is_held_once(self):
        for ms in (50, 600):
            delay = DelayedReceive(ms)
            self.assertFalse(delay.hold(None, 0))
            self.assertFalse(delay.hold(1, 0))
            self.assertEqual(delay.timeout(0), 45)
            self.assertTrue(delay.hold(0, 1))
            end = 1 + ms / 1000
            self.assertTrue(delay.hold(0, end - .001))
            self.assertAlmostEqual(delay.timeout(end - .001), .001)
            self.assertEqual(delay.timeout(end + 1), 0)
            self.assertFalse(delay.hold(0, end))
            self.assertFalse(delay.hold(0, end + .1))
            self.assertEqual(delay.timeout(end), 45)

    def test_requires_fresh_complete_poll(self):
        poll = [(64, 6, 0, 0, 0), (192, 7, 16, 1, 2), (192, 7, 16, 1, 2),
                (192, 7, 16, 4, 2), (192, 7, 16, 5, 2), (64, 10, 0, 0, 0)]
        for split in range(1, len(poll) + 1):
            delay = DelayedReceive(600)
            delay.hold(0, 0)
            for req in poll[:split]:
                delay.control(req, .5)
            delay.hold(0, .6)
            for req in poll[split:]:
                delay.control(req, .7)
            self.assertFalse(delay.status.is_set())
            for req in poll[:1] + poll[2:] + poll[:-1] + [(64, 10, 0, 0, 1)]:
                delay.control(req, .8)
            self.assertFalse(delay.status.is_set())
            for req in poll:
                delay.control(req, .9)
            self.assertTrue(delay.status.is_set())


class BatchTest(unittest.TestCase):
    def test_setup_failure_does_not_report_a_missing_echo(self):
        peer = Cable(Mock(), False, None, 4096)
        with patch.object(Peer, "exercise", side_effect=TimeoutError), patch.object(peer.trace, "report") as report:
            with self.assertRaises(TimeoutError):
                peer.exercise(Mock())
            report.assert_not_called()

    def test_out_of_batch_reply_cannot_cover_gap(self):
        peer = Peer(Mock(), 16)
        peer.send = Mock()

        def serve(done, timeout):
            peer.replies.update(range(1, 9))
            if not done():
                raise TimeoutError

        peer.serve = serve
        with self.assertRaisesRegex(TimeoutError, r"missing sequences \[0\]"):
            peer.variable_echoes()
        self.assertEqual(peer.send.call_count, 8)

    def test_long_series_never_reuses_sequence(self):
        peer = Peer(Mock(), 61440)
        pending = []
        batches = []

        def send(frame):
            seq, = unpack_from("!H", frame, 40)
            self.assertGreater(len(frame), 60)
            pending.append(seq)

        def serve(done, timeout):
            self.assertFalse(done())
            self.assertEqual(len(pending), 8)
            batches.extend(pending)
            peer.replies.update(reversed(pending))
            pending.clear()
            self.assertTrue(done())

        peer.send, peer.serve = send, serve
        peer.variable_echoes()
        self.assertEqual(batches, list(range(61440)))

    def test_benchmark_uses_remaining_sequence_numbers(self):
        peer = Cable(Mock(), True, None, 61440)
        sent = []

        def send(frame):
            seq, = unpack_from("!H", frame, 40)
            self.assertEqual(len(frame), 60)
            sent.append(seq)
            peer.replies.add(seq)

        peer.send = send
        peer.serve = lambda done, timeout: self.assertTrue(done())
        with patch.object(Peer, "exercise"):
            peer.exercise(Mock())
        self.assertEqual(sent, list(range(61440, 65536)))


class OutgoingTest(unittest.TestCase):
    def test_short_transfer_cannot_look_complete(self):
        for mps in (64, 512):
            for size in (59, mps - 4, mps - 3, 1297):
                frame = bytes(size)
                data = pack("<HH", size, size ^ 65535) + frame
                padding = bytes.fromhex("0000ffff") if len(data) % mps == 0 else b""
                self.assertEqual(unpack_ax88772(data + padding, mps), frame)
                for bad in (data[:3], data[:-1], data + padding + bytes(1)):
                    with self.assertRaises(RuntimeError):
                        unpack_ax88772(bad, mps)
                if padding:
                    with self.assertRaises(RuntimeError):
                        unpack_ax88772(data, mps)

    def test_cut_transfer_followed_by_another_block(self):
        # A possible 361-byte buffer layout, not a reconstruction of the wire.
        first = pack("<HH", 1297, 1297 ^ 65535) + ip_packet(1, echo(0, 6739, 16384))
        second = pack("<HH", 293, 293 ^ 65535) + ip_packet(1, echo(0, 6740, 16384))
        with self.assertRaisesRegex(RuntimeError, "buffered 361, expected at least 1301"):
            unpack_ax88772(first[:64] + second, 64)

    def test_short_out_reports_only_observed_boundaries(self):
        trace = EchoTrace(16384)
        first = packet(ip_packet(1, echo(0, 6739, trace.count)))[:64]
        second = packet(ip_packet(1, echo(0, 6740, trace.count)))[:-1]
        parts = [(0, 17, 1000000), (64, 29, 501000000)]
        with self.assertRaises(RuntimeError) as failure:
            trace.decode_out(first + second, 64, parts)
        message = str(failure.exception)
        self.assertIn("offset=0 token=17 +0ms echo-header=6739,", message)
        self.assertIn("offset=64 token=29 +500ms echo-header=6740 complete-icmp", message)
        self.assertEqual(trace.stages, {})
        for data, boundaries in [(first + second, parts[:1]),
                                 (first + b"bad!" + second[4:], parts),
                                 (first + second[:-1], parts)]:
            with self.assertRaises(RuntimeError) as failure:
                trace.decode_out(data, 64, boundaries)
            self.assertNotIn("complete-icmp", str(failure.exception))
        self.assertEqual(trace.decode_out(second, 64, parts[:1]), second[4:])

    def test_partial_out_is_distinct_from_decoded_reply(self):
        trace = EchoTrace(16384)
        reply = ip_packet(1, echo(0, 8339, trace.count))
        block = pack("<HH", len(reply), len(reply) ^ 65535) + reply
        self.assertEqual(len(block), 1301)
        prior = set(range(8339))
        trace.sent(8339, 17)
        trace.outgoing(block[:45], 18)
        self.assertIn("last USB IN", trace.report(prior))
        trace.outgoing(block[:64], 19)
        self.assertIn("USB OUT buffered (64 bytes, token 19)", trace.report(prior))
        trace.outgoing(block[:1280], 20)
        self.assertIn("USB OUT buffered (1280 bytes, token 20)", trace.report(prior))
        trace.record(unpack_ax88772(block, 64), 0)
        self.assertIn("reply decoded", trace.report(prior))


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

    def test_headers_follow_first_missing_sequence(self):
        trace = EchoTrace(4096)
        for seq in (14, 270):
            frame = ip_packet(1, echo(8, seq, trace.count))
            trace.aggregate(trace.record(frame, 8), packet(bytes(59)) + packet(frame))
            trace.sent(seq, 1)
        self.assertIn("n=1366 h0=3b00c4ff h64=1105eefa", trace.report(set(range(14))))
        self.assertIn("n=362 h0=3b00c4ff h64=2501dafe", trace.report(set(range(270))))

    def test_report_uses_observed_header_bytes(self):
        trace = EchoTrace(2)
        block = bytearray(packet(bytes(59)) + packet(bytes(293)))
        block[64] ^= 1
        trace.aggregate(0, bytes(block))
        self.assertIn("h64=2401dafe", trace.report(set()))
        self.assertNotIn("h64=", trace.report({0}))

    def test_all_replies(self):
        trace = EchoTrace(2)
        for seq in range(2):
            trace.record(ip_packet(1, echo(0, seq)), 0)
        self.assertEqual(trace.report({0, 1}), "2 replies decoded")


if __name__ == "__main__":
    unittest.main()
