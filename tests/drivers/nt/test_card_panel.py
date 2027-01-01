# SPDX-License-Identifier: MIT
"""Two captures must precede two clean stops, even on a pixel mismatch."""
import os
import subprocess
from pathlib import Path
import struct
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from PIL import Image

import card
import card_panel
import card_stop

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from intel_gpu import Graphics, PIPES, REGISTERS, brightness, save
from intel_panel import Capture


HANDOVER = b"NT display: test picture 2x1 handed over, moved by 0\r\n"
SECOND = HANDOVER.replace(b"by 0", b"by 64")
DRAW = card.STARTED + b"1 picture\n" + card.DRAWN + b" by reading its memory\n"
STOP = card_stop.STOPPED + b"0x0\n"


class Rehearsal(unittest.TestCase):
    def test_staged_orders(self):
        gpu = Graphics(0x9b41, None, True)
        for fd in gpu.shared.values():
            self.addCleanup(os.close, fd)
        self.addCleanup(gpu.table.close)
        vendor, device = struct.unpack_from("<HH", gpu.config)
        maker, model = struct.unpack_from("<HH", gpu.config, 0x2C)
        if "ANYOS_TEST_BOARD" not in os.environ:
            self.assertEqual((maker, model), (0x1af4, 0x1100))
        for panel in (True, False):
            for trace in (False, True):
                with self.subTest(panel=panel, trace=trace), tempfile.TemporaryDirectory() as work:
                    driver = Path(work) / "model.sys"
                    driver.write_bytes(b"fixture")
                    argv = ["card.py", "--rehearse", "--model", "intel", "--machine", "q35",
                            "--restarts", "1", "--live-start", "live_start", "--card", "none",
                            "--driver", str(driver), "--kernel", "kernel", "--base", work, "--output", work]
                    if panel:
                        argv.append("--intel-panel")
                    if trace:
                        argv.append("--trace")
                    # Intercept the files before disk injection. No kernel or VM needed.
                    with patch.object(sys, "argv", argv), patch.object(subprocess, "run"), \
                            patch.object(card, "overlay", side_effect=InterruptedError) as overlay:
                        with self.assertRaises(InterruptedError):
                            card.main()
                    files = {dest: path for path, dest in overlay.call_args.args[2]}
                    boot = files["/System/Drivers/nt.display"].read_text().split()
                    live = files["/System/gfx/order-live"].read_text().split()
                    self.assertEqual(boot[1:4], [f"{vendor:04x}:{device:04x}",
                                                f"{model:04x}:{maker:04x}", f"{gpu.config[8]:02x}"])
                    self.assertEqual(boot[5:], ["trace"] * trace + ["first"] * panel)
                    self.assertEqual(live, boot[:5] + ["live"] + ["second"] * panel)

    def test_panel_rejects_look(self):
        argv = ["card.py", "--rehearse", "--model", "intel", "--intel-panel", "--look",
                "--restarts", "1", "--live-start", "live_start", "--card", "none",
                "--driver", "driver", "--kernel", "kernel", "--output", "ignored", "--dry"]
        with patch.object(sys, "argv", argv), patch.object(sys, "stderr") as err:
            with self.assertRaises(SystemExit) as failure:
                card.main()
            self.assertEqual(failure.exception.code, 2)
            self.assertIn("look", str(err.write.call_args))

    def test_cpu_in_dry_run(self):
        with tempfile.TemporaryDirectory() as work:
            result = subprocess.run([
                sys.executable, "-B", card.__file__, "--dry", "--rehearse", "--model", "intel",
                "--machine", "q35", "--cpu", "host", "--restarts", "1", "--live-start", "live_start",
                "--intel-panel", "--card", "none", "--driver", "driver", "--kernel", "kernel",
                "--output", work,
            ], capture_output=True, text=True, check=True)
            self.assertEqual(result.stdout.count("-cpu host"), 1)
            self.assertIn("vfio-user-pci", result.stdout)
            self.assertFalse(list(Path(work).iterdir()))


class Replay(unittest.TestCase):
    @staticmethod
    def frame(shift, size=(259, 257)):
        image = Image.new("RGB", size)
        image.putdata([(((x + shift) ^ y) & 255, y & 255, (x + shift) & 255)
                       for y in range(image.height) for x in range(image.width)])
        return image

    def model(self, frames):
        gpu = Graphics(0x9b41, None, True)
        for fd in gpu.shared.values():
            self.addCleanup(os.close, fd)
        self.addCleanup(gpu.table.close)
        regs = gpu.registers
        width, height = frames[0].size
        pitch = (width * 4 + 63) // 64
        pages = (pitch * 64 * height + 4095) // 4096
        for at in (0x6F400, 0x7F008, 0x64000, 0xC8250):
            regs.write(at, 1 << 31)
        regs.write(0xC7204, 1)
        regs.write(0xC8254, 100)
        regs.write(0xC8258, 40)
        regs.write(0x6001C, (width - 1) << 16 | (height - 1))
        regs.write(0x70190, (height - 1) << 16 | (width - 1))
        regs.write(0x70180, 0x84000000)
        regs.write(0x70188, pitch)
        surfaces = []
        for n, frame in enumerate(frames):
            first_page = 1 + n * pages
            surfaces.append(first_page * 4096)
            # Reverse the physical order to make a direct GGTT-as-RAM read fail.
            physical = 0x1000000 + (1 - n) * pages * 4096
            ram = bytearray(pages * 4096)
            data = frame.tobytes("raw", "BGRX", pitch * 64)
            ram[:len(data)] = data
            gpu.ram.append((physical, len(ram), ram))
            for page in range(pages):
                struct.pack_into("<Q", gpu.table, REGISTERS + (first_page + page) * 8,
                                 (physical + page * 4096) | 1)
        return gpu, surfaces

    def exercise(self, frames, *, second=None, reuse_first=False, delayed=False, valid_order=True):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            log = work / "verify.log"
            width, height = frames[0].size
            first = f"NT display: test picture {width}x{height} handed over, moved by 0\r\n".encode()
            if second is None:
                second = first.replace(b"by 0", b"by 64")
            log.write_bytes(DRAW + first)
            args = SimpleNamespace(stay=0, work=False, restarts=1, intel_panel=True)
            gpu, surfaces = self.model(frames)
            observer = Capture(work / "model.png")

            def flip(address):
                gpu.registers.write(0x7019C, address)
                gpu.registers.started[PIPES[0]] -= 1
                gpu.update()

            def restart(*args, **kwargs):
                flip(surfaces[0 if reuse_first else 1])
                log.write_bytes(log.read_bytes() + DRAW + (second[:-3] if delayed else second))

            flip(surfaces[0])
            guest = SimpleNamespace(log=log, process=SimpleNamespace(poll=lambda: None), command=restart)
            events = []
            ticks = iter((1, 2, 3))

            def capture(seconds):
                if seconds == .2:
                    self.assertEqual(events, ["frame", "stop"])
                    self.assertFalse((work / "panel-2.request").exists())
                    if delayed:
                        log.write_bytes(log.read_bytes() + second[-3:])
                    else:
                        log.write_bytes(log.read_bytes() + b"NT display: no picture from the card\n")
                    return
                before = observer.turn
                observer.poll(next(ticks), gpu, PIPES, REGISTERS, brightness, save)
                if observer.turn > before:
                    events.append("frame")
                else:
                    self.assertEqual(events, ["frame", "stop"])
                    self.assertTrue((work / "panel-restart.ready").exists())

            def stop(_, turn):
                events.append("stop")
                log.write_bytes(log.read_bytes() + card_stop.STOPPED + b"0x0\n")
                return True, "clean"

            with patch.object(time, "sleep", capture):
                said = card.restarts(guest, args, time.monotonic() + 10, stop)
            expected = ["frame", "stop"]
            if second:
                expected.append("frame")
                if valid_order:
                    expected.append("stop")
            self.assertEqual(events, expected)
            return said


class Restart(Replay):
    def setUp(self):
        frame = self.frame(0, (2, 1))
        self.frames = (frame, self.frame(64, (2, 1)))

    def test_timeout_during_connector_query_does_not_send_stop(self):
        for prefix in (b"", DRAW + HANDOVER + STOP):
            for suffix in (b"", SECOND[:-1], b"NT display: output 200707 connector 0x5 free (0x0)\n"):
                with self.subTest(prefix=prefix, suffix=suffix), tempfile.TemporaryDirectory() as work:
                    log = Path(work) / "log"
                    log.write_bytes(prefix + DRAW + suffix)
                    guest = SimpleNamespace(log=log, process=SimpleNamespace(poll=lambda: None))
                    args = SimpleNamespace(restarts=1, intel_panel=True)
                    calls = []
                    def stop(_, turn):
                        calls.append(turn)
                        return True, "clean"
                    said = card.restarts(guest, args, 0, stop, patience=0)
                    self.assertEqual(calls, [])
                    self.assertIn("WITHOUT a stop", said[-1])

    def test_timeout_checks_only_the_current_start(self):
        previous = DRAW + HANDOVER + STOP
        for text, expected in (
            (DRAW + HANDOVER, [1]),
            (DRAW + SECOND, []),
            (previous + DRAW + SECOND, [2]),
            (previous + DRAW + HANDOVER, []),
            (previous + DRAW + SECOND * 2, []),
            (previous + DRAW + SECOND.replace(b"64", b"640"), []),
            (previous + SECOND + DRAW, []),
            (previous + card.STARTED + b"1 picture\n" + SECOND, []),
            (previous + DRAW + b"NT display: no picture from the card", []),
            (previous + DRAW + SECOND + STOP, []),
        ):
            with self.subTest(text=text), tempfile.TemporaryDirectory() as work:
                log = Path(work) / "log"
                log.write_bytes(text)
                guest = SimpleNamespace(log=log, process=SimpleNamespace(poll=lambda: None))
                calls = []
                def stop(_, turn):
                    calls.append(turn)
                    return True, "clean"
                args = SimpleNamespace(restarts=1, intel_panel=True)
                card.restarts(guest, args, 0, stop, patience=0)
                self.assertEqual(calls, expected)

    def test_wait_for_complete_second_line(self):
        said = self.exercise(self.frames, delayed=True)
        self.assertEqual(said[-1], "RESTART PASS")

    def test_exact(self):
        said = self.exercise(self.frames)
        self.assertIn("moved by 64", said[2])
        self.assertEqual(said[-1], "RESTART PASS")

    def test_wrong_pixels_still_stop(self):
        said = self.exercise((self.frame(64, (2, 1)), self.frames[1]))
        self.assertIn("different pixels", said[0])
        self.assertNotIn("RESTART PASS", said)

    def test_missing_second_handover(self):
        said = self.exercise(self.frames, second=b"")
        self.assertIn("RESTART start 2: no right pictures", said)
        self.assertNotIn("RESTART PASS", said)

    def test_wrong_mode(self):
        self.assertNotIn("RESTART PASS", self.exercise(self.frames, second=SECOND.replace(b"2x1", b"1x2")))

    def test_duplicate_handover(self):
        self.assertNotIn("RESTART PASS", self.exercise(self.frames, second=SECOND * 2, valid_order=False))

    def test_live_order(self):
        self.assertEqual(card_panel.live_order("order trace\n", True), "order live second\n")
        self.assertEqual(card_panel.live_order("order trace\n", False), "order live\n")

    def test_wrong_shift(self):
        for second in (HANDOVER, SECOND.replace(b"64", b"640"), SECOND.split(b",")[0] + b"\n"):
            self.assertNotIn("RESTART PASS", self.exercise(self.frames, second=second, valid_order=False))

    def test_panel_restart_keeps_only_the_device_and_driver_identity(self):
        identity = "00:02.0 8086:9b41 1100:1af4 02 " + "a" * 64
        for suffix in ("", " trace", " first", " trace first"):
            with self.subTest(suffix=suffix):
                self.assertEqual(card_panel.live_order(identity + suffix + "\n", True),
                                 identity + " live second\n")
        self.assertEqual(card_panel.live_order(identity + " trace\n", False), identity + " live\n")

    def test_incomplete_duplicate_does_not_authorize_stop(self):
        for turn, text, line in ((1, DRAW + HANDOVER, HANDOVER),
                                 (2, DRAW + HANDOVER + STOP + DRAW + SECOND, SECOND)):
            self.assertTrue(card.panel_ready(text, turn))
            self.assertFalse(card.panel_ready(text + line[:-2], turn))

    def test_final_log_requires_both_starts_and_complete_stops(self):
        pair = DRAW + HANDOVER + STOP + DRAW + SECOND + STOP
        for text in (pair.replace(card.STARTED, b"", 1), pair + card.STARTED,
                     pair.rstrip(), pair.replace(STOP, STOP.rstrip() + b" error\n", 1)):
            with self.subTest(text=text):
                self.assertFalse(card_panel.check_stops(text, card.DRAWN))

    def test_bad_stops(self):
        first = DRAW + HANDOVER + STOP
        pair = first + DRAW + SECOND + STOP
        self.assertTrue(card_panel.check_stops(pair, card.DRAWN))
        for text in (first, pair + first, pair + card_stop.CUT_OFF, pair.replace(b"0x0", b"0x01"),
                     first + SECOND + DRAW + STOP, first + DRAW + STOP + SECOND, pair + HANDOVER,
                     pair.replace(b"by 0", b"by 64"), pair.replace(b"by 64", b"by 0")):
            self.assertFalse(card_panel.check_stops(text, card.DRAWN))


class ShiftedRestart(Replay):
    """Simulated output independent of the reference generator and GGTT reader."""
    def test_retained_first_frame_fails_at_second_start(self):
        first = self.frame(0)
        said = self.exercise((first, first))
        self.assertIn("RGB matches", said[0])
        self.assertIn("FAIL panel 2: different pixels", said)
        self.assertNotIn("RESTART PASS", said)

    def test_new_picture_in_unselected_memory_fails(self):
        said = self.exercise((self.frame(0), self.frame(64)), reuse_first=True)
        self.assertIn("FAIL panel 2: different pixels", said)
        self.assertNotIn("RESTART PASS", said)

    def test_second_motif_passes(self):
        said = self.exercise((self.frame(0), self.frame(64)))
        self.assertEqual(sum("RGB matches" in line for line in said), 2)
        self.assertEqual(said[-1], "RESTART PASS")


if __name__ == "__main__":
    unittest.main()
