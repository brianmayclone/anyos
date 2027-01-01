"""Recorded message shapes for the Android graphics probe, with no guest."""
import unittest

from axe_graphics import verify


def log(driver=b"venus", device=b"Virtio-GPU Venus (llvmpipe)"):
    return (b"AXE Vulkan driver " + driver + b"\n"
            b'GLES renderer "ANGLE (Mesa, Vulkan 1.3, ' + device + b')"\n'
            b'GLES PASS\nPROBE device "' + device + b'" Vulkan 1.3 type ' +
            (b"4" if driver == b"lavapipe" else b"2") + b"\n"
            b'PROBE 20 rounds, 1.00 ms each\nPROBE PASS\nAXE_WINDOW_CLOSED 0\r\n')


class AndroidGraphics(unittest.TestCase):
    def test_service(self):
        verify(log(), broken=False, spawned=2)

    def test_local(self):
        verify(log(b"lavapipe", b"llvmpipe"), broken=True, spawned=0)

    def test_device_and_rounds(self):
        for bad in (log(b"lavapipe", b"unrelated"), log(b"lavapipe", b"llvmpipe").replace(b"type 4", b"type 2")):
            with self.assertRaises(RuntimeError):
                verify(bad, broken=True, spawned=0)
        for bad in (log().replace(b"llvmpipe", b"other", 1), log().replace(b"20 rounds", b"1 rounds")):
            with self.assertRaises(RuntimeError):
                verify(bad, broken=False, spawned=2)

    def test_worker_mismatch(self):
        with self.assertRaises(RuntimeError):
            verify(log(), broken=False, spawned=0)
        with self.assertRaises(RuntimeError):
            verify(log(b"lavapipe", b"llvmpipe"), broken=True, spawned=1)

    def test_both_renderers(self):
        for source in (log().replace(b"Venus", b"other", 1),
                       log().replace(b"Venus (llvmpipe)\" Vulkan", b'wrong" Vulkan'),
                       log().replace(b"ANGLE", b"other"), log(b"lavapipe")):
            with self.subTest(source=source), self.assertRaises(RuntimeError):
                verify(source, broken=False, spawned=2)

    def test_incomplete_or_failed_run(self):
        for marker in (b"GLES PASS", b"PROBE PASS", b"AXE_WINDOW_CLOSED 0"):
            for bad in (b"", b"FAIL", marker + b"\n" + marker):
                with self.subTest(marker=marker, bad=bad), self.assertRaises(RuntimeError):
                    verify(log().replace(marker, bad), broken=False, spawned=1)
        for end in (b"01\n", b"1\n", b"0"):
            with self.assertRaises(RuntimeError):
                verify(log().split(b"CLOSED ")[0] + b"CLOSED " + end, broken=False, spawned=1)
