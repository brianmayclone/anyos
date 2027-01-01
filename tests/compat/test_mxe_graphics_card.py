# SPDX-License-Identifier: MIT
"""Synthetic Metal logs exercise the verifier without requiring a graphics card."""
import unittest
from unittest.mock import Mock, patch

from mxe_graphics_card import preview, region, verify

CPU = "llvmpipe (LLVM 19.1.7, 256 bits)"
RTX = "NVIDIA GeForce RTX 5090"
WORKER = b"wxe spawn: '/System/bin/graphics-service.exe'\r\n"


def report(name):
    return f'MXE_CARD name="{name}" pixel=ff0000ff compute=966 elapsed_us=215 failures=0\r\n'.encode()


def service(device, modules):
    return (WORKER + f'graphics service: {device} is ready\r\n'
            'graphics open: worker=42\r\n'
            f'MXE Metal: Venus device "Virtio-GPU Venus ({device})"\r\n'
            f'graphics submit: worker=42 module={modules}\r\n'.encode())


class MetalTest(unittest.TestCase):
    def test_preview_requires_both_bands(self):
        black = bytes(480 * 3)
        band = (b"\xff\0\0" * 160 + b"\0\xff\0" * 160 + b"\0\0\xff" * 160)
        picture = black * 16 + band * 24 + black * 190
        self.assertIsNone(region((480, 270), picture + black * 40))
        self.assertEqual(region((480, 270), picture + band * 24 + black * 16), (0, 16, 252, 1440))

    def test_motion_outside_preview_is_ignored(self):
        black = bytes(480 * 3)
        band = b"\xff\0\0" * 160 + b"\0\xff\0" * 160 + b"\0\0\xff" * 160
        initial = black * 16 + band * 24 + black * 190 + band * 24 + black * 16
        desktop = b"\xff" * 2880 + initial[2880:]
        video = desktop[:144000] + b"\xff" * 2880 + desktop[146880:]
        frames = [((480, 270), pixels) for pixels in (initial, desktop, video)]
        with patch("mxe_graphics_card.frame", side_effect=frames) as grab, patch("mxe_graphics_card.time.sleep"):
            self.assertEqual(preview(Mock(), lambda: 10), 960)
            self.assertEqual(grab.call_count, 3)

    def test_previous_worker_does_not_count(self):
        sample = b"graphics submit: worker=1 module=nvoglv64.dll\n"
        data = service(RTX, "real.dll")
        for wrong in (sample + data, data + sample, service(RTX, "nvoglv64.dll").replace(b"open: worker=42", b"open: worker=9")):
            with self.assertRaises(RuntimeError):
                verify(wrong, app=True)

    def test_idle_workers_on_desktop(self):
        idle = b"graphics open: worker=13\n"
        data = service(RTX, "nvoglv64.dll")
        verify(idle + data + idle, app=True)
        for wrong in (data.replace(b"MXE Metal:", idle + b"MXE Metal:"),
                      idle + data.replace(b"submit: worker=42", b"submit: worker=13")):
            with self.assertRaises(RuntimeError):
                verify(wrong, app=True)

    def test_failed_presentation(self):
        data = service(RTX, "nvoglv64.dll")
        verify(data, app=True)
        with self.assertRaises(RuntimeError):
            verify(data + b"MXE Metal FAIL: command buffer for presentation failed\n", app=True)

    def test_local(self):
        data = f'MXE Metal: local device "{CPU}"\n'.encode() + report(CPU)
        self.assertEqual(verify(data, local=True), (CPU, 215))
        for wrong in (WORKER + data, data.replace(CPU.encode(), RTX.encode()), data.replace(b"local", b"Venus")):
            with self.assertRaises(RuntimeError):
                verify(wrong, local=True)

    def test_processor_model(self):
        name = CPU
        data = service(CPU, "real.dll") + report(name)
        self.assertEqual(verify(data, model=True), (name, 215))
        with self.assertRaises(RuntimeError):
            verify(data.replace(b"real.dll", b"real.dll=0"), model=True)
        with self.assertRaises(RuntimeError):
            verify(data.replace(b"real.dll", b"nvoglv64.dll"))

    def test_hardware(self):
        name = RTX
        data = service(RTX, "NVoglv64.DLL") + report(name)
        self.assertEqual(verify(data), (name, 215))
        with self.assertRaises(RuntimeError):
            verify(data.replace(b"5090", b"4090"))
        with self.assertRaises(RuntimeError):
            verify(data.replace(b"NVoglv64.DLL", b"real.dll"), model=True)

    def test_submit_must_belong_to_service(self):
        for modules in ("nvoglv64.dll=0", "real.dll=3", "nvoglv64.dll real.dll=1",
                        "nvoglv64.dll lvp.dll=1", "nvoglv64.dll swrast.dll=1"):
            with self.subTest(modules=modules), self.assertRaises(RuntimeError):
                verify(service(RTX, modules), app=True)
        with self.assertRaises(RuntimeError):
            verify(service(RTX, "nvoglv64.dll").replace(b"graphics submit:", b"other:"), app=True)

    def test_application_still_needs_consistent_traces(self):
        name = RTX
        data = service(RTX, "nvoglv64.dll")
        self.assertEqual(verify(data, app=True), (name, None))
        for wrong in (data.removeprefix(WORKER), data.replace(b"MXE Metal:", b""),
                      data.replace(RTX.encode(), CPU.encode(), 1), data + service(CPU, "real.dll=1")):
            with self.assertRaises(RuntimeError):
                verify(wrong, app=True)

    def test_kernel_timestamp_after_success(self):
        name = RTX
        data = service(RTX, "nvoglv64.dll") + report(name).rstrip()
        self.assertEqual(verify(data + b"[42287] [exfat-commit] message\n"), (name, 215))
        for suffix in (b"1[42287]", b"[]", b"[42x]", b" [42287]", b"[42287", b"error"):
            with self.assertRaises(RuntimeError):
                verify(data + suffix)

    def test_one_correct_probe_report(self):
        data = service(RTX, "nvoglv64.dll")
        line = report(RTX)
        for wrong in (b"", report(f"Virtio-GPU Venus ({RTX})"), line * 2, line + line.replace(b"966", b"965"), report(CPU), line.replace(b"ff0000ff", b"00000000"),
                      line.replace(b"966", b"965"), line.replace(b"215", b"0"), line.replace(b"failures=0", b"failures=1")):
            with self.subTest(line=wrong), self.assertRaises(RuntimeError):
                verify(data + wrong)


if __name__ == "__main__":
    unittest.main()
