"""Offline checks for the LXE graphics service evidence (#3105)."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from linux_graphics_card import WORKER, device_name, prove, registration_times, renderer_name, seconds, summary


MODEL = "llvmpipe (LLVM 19.1.7, 256 bits)"
VENUS = f"Virtio-GPU Venus ({MODEL})"
RENDERER = f"GL_RENDERER   = zink ({VENUS})\n"


class GraphicsCardTest(unittest.TestCase):
    def test_registration_excludes_the_processor_after_a_timeout(self):
        start = b"] [OK] Graphics service: starts with the Windows driver\r\n"
        ready = b"] [OK] Graphics service: Vulkan is ready\r\n"
        failed = b"] [WARN] Graphics service: the Windows driver does not work, the processor draws\r\n"
        log = (b"[10" + start + b"[245" + ready + b"[300" + start + b"[30300" + failed +
               b"[30500" + ready + b"[31000" + start + b"[47100" + ready)
        self.assertEqual(list(registration_times(log)), [235, 16100])

    def test_only_the_model_accepts_a_processor_behind_venus(self):
        self.assertEqual(device_name(VENUS, True), MODEL)
        with self.assertRaises(RuntimeError):
            device_name(VENUS, False)
        with self.assertRaises(RuntimeError):
            device_name(MODEL, True)

    def test_summary_checks_the_first_device(self):
        card = f"deviceType = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU\ndeviceName = {VENUS}\n"
        cpu = f"deviceType = PHYSICAL_DEVICE_TYPE_CPU\ndeviceName = {MODEL}\n"
        self.assertEqual(summary(card + cpu, True), (MODEL, "DISCRETE_GPU"))
        with self.assertRaises(RuntimeError):
            summary(cpu + card, True)

    def test_renderer_must_match_the_selected_device(self):
        renderer = renderer_name(RENDERER, MODEL, True)
        self.assertEqual(renderer, f"zink ({VENUS})")
        self.assertEqual(device_name(renderer, True), MODEL)
        for text in ("", f"GL_RENDERER = {VENUS}", "GL_RENDERER = zink (Virtio-GPU Venus (other))"):
            with self.subTest(text=text), self.assertRaises(RuntimeError):
                renderer_name(text, MODEL, True)

    def test_similar_card_names_must_match_in_full(self):
        a, b = "NVIDIA GeForce RTX 5080", "NVIDIA GeForce RTX 5090"
        for selected, other in ((a, b), (b, a)):
            with self.subTest(selected=selected):
                renderer = f"zink (Virtio-GPU Venus ({selected}))"
                text = f"GL_RENDERER: {renderer}\r\n"
                self.assertEqual(renderer_name(text, selected, False), renderer)
                with self.assertRaisesRegex(RuntimeError, "another device"):
                    renderer_name(text, other, False)

    def test_parentheses_inside_a_card_name_are_preserved(self):
        name = "Intel(R) Graphics (Integrated)"
        renderer = f"zink (Virtio-GPU Venus ({name}))"
        self.assertEqual(device_name(renderer, False), name)
        self.assertEqual(renderer_name(f"OpenGL renderer string: {renderer}", name, False), renderer)

    def test_child_success_cannot_hide_a_failed_launcher(self):
        guest = Mock(done=rb"lxe exit: tid=\d+ parent=7 code=0 ")
        guest.log.read_bytes.return_value = b""
        failed = b"lxe exit: tid=9 parent=8 code=0 \nlxe exit: tid=8 parent=7 code=1 "
        guest.wait.return_value = failed
        with tempfile.TemporaryDirectory() as folder:
            with self.assertRaisesRegex(RuntimeError, "unsuccessful exit"):
                prove(guest, Path(folder), model=True)
            self.assertRegex(failed, guest.wait.call_args.args[0])
            self.assertEqual((Path(folder) / "vulkaninfo.log").read_bytes(), failed)

    def test_late_registration_does_not_hide_a_failed_caller(self):
        guest = Mock(done=rb"lxe exit: tid=8 parent=7 code=0 ")
        guest.wait.return_value = b"lxe exit: tid=8 parent=7 code=1 "
        start = b"[500] [OK] Graphics service: starts with the Windows driver\n"
        guest.log.read_bytes.side_effect = [start, start + b"[17000] [OK] Graphics service: Vulkan is ready\n"]
        with tempfile.TemporaryDirectory() as folder, patch("linux_graphics_card.time.sleep"), patch("builtins.print") as out:
            with self.assertRaisesRegex(RuntimeError, "unsuccessful exit"):
                prove(guest, Path(folder))
            out.assert_called_once_with("LXE", "Windows graphics service registration: 16500 ms (over 15 s)", flush=True)

    def test_i386_cannot_reuse_the_previous_programs_renderer(self):
        guest = Mock(done=rb"lxe exit: tid=\d+ parent=7 code=0 ")
        done = "lxe exit: tid=8 parent=7 code=0 "
        frames = "30 frames in 5.0 seconds = 6.0 FPS"
        chunks = iter([
            f"deviceType = PHYSICAL_DEVICE_TYPE_DISCRETE_GPU\ndeviceName = {VENUS}\n{done}",
            f"Selected GPU 0: {VENUS}, type: DiscreteGpu\n{done}",
            f"[100] first_present size=500x500\n[600] {done}",
            RENDERER + frames, done, frames, done,
        ])
        log = bytearray()

        def wait(pattern, timeout):
            part = next(chunks).encode()
            self.assertRegex(part, pattern)
            log.extend(part)
            return part

        guest.log.read_bytes.side_effect = lambda: bytes(log)
        guest.enter.side_effect = lambda command: log.extend(WORKER)
        guest.wait.side_effect = wait
        with tempfile.TemporaryDirectory() as folder, patch("linux_graphics_card.moving", return_value=600):
            with self.assertRaisesRegex(RuntimeError, "expected Zink"):
                prove(guest, Path(folder), model=True, i386=True)
            self.assertIn(RENDERER, (Path(folder) / "glxgears.log").read_text())
            self.assertNotIn(RENDERER, (Path(folder) / "glxgears32.log").read_text())

    def test_untimed_presentation_includes_the_quiet_interval(self):
        log = ("[100] start\n[500] window\nfirst_present size=500x500\n"
               "[2400] frame\n[2450] lxe exit: tid=2\n[2500] lxe exit: tid=1\n[2900] idle\n")
        self.assertEqual(seconds(log), 2.0)

    def test_invalid_timing_has_no_frame_rate(self):
        for size, end in (("500x5000", 200), ("500x500", 100), ("500x500", 90)):
            with self.subTest(size=size, end=end), self.assertRaises(RuntimeError):
                seconds(f"[100] first_present size={size}\n[{end}] lxe exit: tid=1\n")


if __name__ == "__main__":
    unittest.main()
