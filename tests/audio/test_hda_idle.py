# SPDX-License-Identifier: MIT
"""Check QEMU HDA playback around and during capture."""
import unittest

from hda_idle_trace import (verify, verify_denial, verify_capture, verify_input_only,
                            verify_input_release, verify_output, verify_termination)


PLAY = "st #4: start 1 (ring buf 123 bytes)"
STOP_PLAY = "st #4: stop 1"
RECORD = "st #0: start 1 (ring buf 123 bytes)"
STOP_RECORD = "st #0: stop 1"
TRACE = [PLAY, STOP_PLAY, RECORD, PLAY, STOP_PLAY, STOP_RECORD, PLAY, STOP_PLAY]


class TerminationTest(unittest.TestCase):
    def test_require_matched_child_and_parent_exit(self):
        lines = [b"spawn: '/System/bin/hdaprobe' -> T21 (flat)",
                 b"spawn: '/System/bin/hdaprobe' -> T22 (flat)",
                 b"HDA child 22 status 4294967294", b"PASS HDA child terminated",
                 b"lxe exit: tid=21 parent=11 code=0 waiter=0"]
        log = b"\n".join(lines)
        verify_termination(log)
        for old, new in ((b"T22", b"T21"), (b"child 22", b"child 21"),
                         (b"tid=21", b"tid=22"), (b"code=0", b"code=1"),
                         (b"4294967294", b"4294967295")):
            with self.assertRaises(ValueError):
                verify_termination(log.replace(old, new))
        for bad in (lines[:-1], lines + lines[-1:], lines[:3] + lines[3:][::-1]):
            with self.assertRaises(ValueError):
                verify_termination(b"\n".join(bad))


class DeniedOnlyTest(unittest.TestCase):
    def test_idle_controller_required(self):
        idle = ["write OUT4 CTL : 0x1", "read  OUT4 CTL : 0x0"]
        verify_denial(idle, 0)
        with self.assertRaises(ValueError):
            verify_denial([], 0)
        with self.assertRaises(ValueError):
            verify_denial(idle, 4)
        for event in (PLAY, RECORD, STOP_RECORD, STOP_PLAY, "write IN0 CTL : 0x2",
                      "read  OUT4 CTL : 0x1e", "hda_audio_overrun"):
            with self.subTest(event=event), self.assertRaises(ValueError):
                verify_denial(idle + [event], 0)


class HdaIdleTraceTest(unittest.TestCase):
    def test_playback_before_during_and_after_capture(self):
        verify(TRACE.copy())

    def test_denied_and_duplex_sequences_are_distinct(self):
        output = [PLAY, STOP_PLAY] * 3
        verify(output, deny=True)
        with self.assertRaises(ValueError):
            verify(output)
        with self.assertRaises(ValueError):
            verify(TRACE.copy(), deny=True)

    def test_denied_capture_rejects_any_input_stream(self):
        output = [PLAY, STOP_PLAY] * 3
        for stream in range(4):
            extra = [event.replace("#0", f"#{stream}") for event in (RECORD, STOP_RECORD)]
            with self.subTest(stream=stream), self.assertRaises(ValueError):
                verify(output + extra, deny=True)

    def test_swapped_events(self):
        for i in range(len(TRACE) - 1):
            lines = TRACE.copy()
            lines[i], lines[i + 1] = lines[i + 1], lines[i]
            with self.subTest(swapped=i), self.assertRaises(ValueError):
                verify(lines)

    def test_missing_stop_including_final_playback(self):
        for i in (1, 4, 5, 7):
            with self.subTest(missing=i), self.assertRaises(ValueError):
                verify(TRACE[:i] + TRACE[i + 1:])

    def test_extra_starts_including_after_last_stop(self):
        for i in range(len(TRACE) + 1):
            for start in (PLAY, RECORD):
                with self.subTest(at=i, start=start), self.assertRaises(ValueError):
                    verify(TRACE[:i] + [start] + TRACE[i:])

    def test_extra_complete_playback_cycle(self):
        with self.assertRaises(ValueError):
            verify(TRACE + [PLAY, STOP_PLAY])


class InputOnlyTest(unittest.TestCase):
    def test_disconnect_before_optional_gain_reads(self):
        adc, pin, gain = 0x00470600, 0x00570700, 0x004b2000
        for tail in ([adc, pin], [adc, pin, gain, gain]):
            verify_input_release(tail, 0)
            with self.assertRaises(ValueError):
                verify_input_release(tail, 4)
        for tail in ([], [adc], [pin], [pin, adc], [adc, gain, pin],
                     [adc | 32, pin], [adc, pin | 32], [adc, pin, adc | 32]):
            with self.subTest(tail=tail), self.assertRaises(ValueError):
                verify_input_release(tail, 0)

    start = "st #0: start 2 (ring buf 65536 bytes)"
    stop = "st #0: stop 2"
    lap = ["read IN0 LPIB: 0x8000", "read IN0 LPIB: 0x0"]

    def test_reopen_needs_two_complete_runs(self):
        full = [self.start] + self.lap * 5 + [self.stop]
        short = [self.start] + self.lap * 3 + [self.stop]
        verify_input_only(full * 2, runs=2)
        for trace in (full, full * 3, short + full, full + short, full + [PLAY] + full):
            with self.assertRaises(ValueError):
                verify_input_only(trace, runs=2)

    def test_run_without_start_event(self):
        full = [self.start] + self.lap * 4 + [self.stop]
        for ctl in ("write IN0 CTL : 0x2", "read IN0 CTL : 0x1e", "write OUT4 CTL : 0x2"):
            with self.assertRaises(ValueError):
                verify_input_only(full + [ctl])
        with self.assertRaises(ValueError):
            verify_input_only(["read OUT4 CTL : 0x2"] + full)

    def test_read_limit_and_order(self):
        def run(positions):
            return [self.start] + [f"read IN0 LPIB: {n % 65536:#x}" for n in positions] + [self.stop]

        prefix = list(range(4096, 237569, 4096))
        first = run(prefix + [240000])
        second = run(prefix + [250000])
        report = (b"HDA synthetic frames=60000 edges=1250\n"
                  b"HDA child 44 status 4294967294 HDA synthetic frames=60000 edges=1250\n"
                  b"HDA synthetic frames=60416 edges=1259\n")
        verify_input_only(first + second, runs=2, guest_log=report)
        for bad in (report.replace(b"60416", b"62500"), report.replace(b"60000", b"60416"),
                    report.replace(b"child 44 status 4294967294 ", b"\n"), b""):
            with self.assertRaises(ValueError):
                verify_input_only(first + second, runs=2, guest_log=bad)
        with self.assertRaises(ValueError):
            verify_input_only(second + first, runs=2, guest_log=report)

    def test_wraps_and_minimum(self):
        verify_input_only([self.start] + self.lap * 4 + [self.stop])
        prefix = [self.start] + self.lap * 3
        last = 240000 - 3 * 65536
        verify_input_only(prefix + [f"read IN0 LPIB: {last:#x}", self.stop])
        with self.assertRaises(ValueError):
            verify_input_only(prefix + [f"read IN0 LPIB: {last - 4:#x}", self.stop])

    def test_only_progress_from_running_input_counts(self):
        for reads in ([], self.lap[:1] * 8, self.lap * 3,
                      ["read IN1 LPIB: 0x8000", "read IN1 LPIB: 0x0"] * 4):
            with self.subTest(reads=reads), self.assertRaises(ValueError):
                verify_input_only(self.lap * 4 + [self.start] + reads + [self.stop] + self.lap * 4)

    def test_invalid_cursor_or_overrun_despite_full_laps(self):
        for line in ("read IN0 LPIB: 0x8001", "read IN0 LPIB: 0x10000",
                     "read IN0 LPIB: 0xffffffff", "hda_audio_overrun"):
            with self.subTest(line=line), self.assertRaises(ValueError):
                verify_input_only([self.start, line] + self.lap * 4 + [self.stop])

    def test_exact_input_stream_and_tag(self):
        reads = self.lap * 4
        for start, stop in (("", self.stop), (self.start, ""), (self.stop, self.start),
                            (self.start.replace("start 2", "start 1"), self.stop),
                            (self.start.replace("65536", "131072"), self.stop),
                            (self.start, STOP_RECORD)):
            with self.subTest(start=start, stop=stop), self.assertRaises(ValueError):
                verify_input_only([start] + reads + [stop])

    def test_extra_dma_events(self):
        lines = [self.start] + self.lap * 4 + [self.stop]
        for extra in ([PLAY], [STOP_PLAY], [PLAY, STOP_PLAY], [self.start], [self.stop]):
            for at in (0, 3, len(lines)):
                with self.subTest(extra=extra, at=at), self.assertRaises(ValueError):
                    verify_input_only(lines[:at] + extra + lines[at:])


class OutputTest(unittest.TestCase):
    def test_exact_bursts_and_damaged_captures(self):
        positive = b"\x01\x00" * 2
        negative = b"\xff\xff" * 2
        tones = [(positive * half + negative * half) * (4800 // half)
                 for half in (48, 32, 24)]
        data = bytes(12).join(tones)
        verify_output(data)
        for damaged in (data[4:], data[:-4], bytes(4) + data[4:],
                        negative + data[4:], bytes(2) + data[2:],
                        data[:400] + bytes(4) + data[400:]):
            with self.assertRaises(ValueError):
                verify_output(damaged)


class CaptureTest(unittest.TestCase):
    def setUp(self):
        self.data = bytes(4).join(
            (b"\x01\x00" * period + b"\xff\xff" * period) * (9600 // period)
            for period in (96, 64, 48)
        )
        self.lines = []
        for event in TRACE:
            if event == STOP_PLAY:
                self.lines.append("read OUT4 LPIB: 0x9600")  # 9600 stereo frames
            self.lines.append(event.replace("123 bytes", "131072 bytes"))

    def test_exact_dma_minimum(self):
        verify_capture(self.lines, self.data)

    def test_denied_capture_requires_output_only(self):
        output = [line for line in self.lines if "st #0:" not in line]
        verify_capture(output, self.data, deny=True)
        with self.assertRaisesRegex(ValueError, "DMA sequence"):
            verify_capture(output, self.data)
        with self.assertRaisesRegex(ValueError, "DMA sequence"):
            verify_capture(self.lines, self.data, deny=True)
        with self.assertRaisesRegex(ValueError, "DMA sequence"):
            verify_capture(output + [RECORD, STOP_RECORD], self.data, deny=True)

    def test_denied_capture_still_checks_pcm(self):
        output = [line for line in self.lines if "st #0:" not in line]
        wrong_sign = b"\xff\xff" * 2 + self.data[4:]
        with self.assertRaisesRegex(ValueError, "waveform"):
            verify_capture(output, wrong_sign, deny=True)

    def test_short_or_missing_middle_cursor(self):
        for replacement in ("read OUT4 LPIB: 0x95fc", "read IN0 LPIB: 0x9600", ""):
            lines = self.lines.copy()
            lines[5] = replacement
            with self.subTest(cursor=replacement), self.assertRaisesRegex(ValueError, "short output DMA"):
                verify_capture(lines, self.data)

    def test_codec_overrun_despite_complete_output(self):
        self.lines.insert(5, "hda_audio_overrun")
        with self.assertRaisesRegex(ValueError, "codec overrun"):
            verify_capture(self.lines, self.data)

    def test_invalid_cursor_preserves_pcm_failure(self):
        self.lines[5] = "read OUT4 LPIB: 0x9601"
        with self.assertRaisesRegex(ValueError, "DMA cursor.*burst lengths"):
            verify_capture(self.lines, self.data[:-4])

    def test_dma_and_pcm_failures_reported_together(self):
        self.lines.remove("read OUT4 LPIB: 0x9600")
        with self.assertRaises(ValueError) as caught:
            verify_capture(self.lines, self.data[:-4])
        self.assertIn("short output DMA", str(caught.exception))
        self.assertIn("burst lengths", str(caught.exception))


if __name__ == "__main__":
    unittest.main()
