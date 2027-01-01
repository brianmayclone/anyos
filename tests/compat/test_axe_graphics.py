"""Recorded message shapes for the Android graphics probe, with no guest."""
import unittest

from axe_graphics import verify, verify_startup


def log(driver=b"venus", device=b"Virtio-GPU Venus (llvmpipe)"):
    return (b"AXE Vulkan driver " + driver + b"\n"
            b'GLES renderer "ANGLE (Mesa, Vulkan 1.3.0 (' + device + b' (0x00000000)), model-1.0)"\n'
            b'GLES PASS\nPROBE device "' + device + b'" Vulkan 1.3 type ' +
            (b"4" if driver == b"lavapipe" else b"2") + b"\n"
            b'PROBE 20 rounds, 1.00 ms each\nPROBE PASS\nAXE_WINDOW_CLOSED 0\r\n')


class AndroidGraphics(unittest.TestCase):
    def test_failed_driver_not_missing_worker(self):
        started = b"Graphics service: starts with the Windows driver C:\\anyos-test\\driver.json\n"
        failed = b"graphics service: cannot load the driver (126)\n"
        fallback = b"the Windows driver does not work"
        verify_startup(started + failed + fallback, broken=True)
        with self.assertRaises(RuntimeError):
            verify_startup(started.replace(b"driver.json", b"other.json"), broken=False)
        for bad in (started + fallback, started + failed, started + fallback + failed,
                    failed + started + fallback, b"no export WxeGraphicsWorker\n" + started + failed + fallback):
            with self.assertRaises(RuntimeError):
                verify_startup(bad, broken=True)

    def test_working_cpu_service(self):
        started = b"Graphics service: starts with the Windows driver C:\\anyos-test\\driver.json\n"
        device = b"graphics service: llvmpipe (LLVM) is ready (queue family 0)\n"
        ready = b"Graphics service: Vulkan is ready\n"
        app = b"AXE Vulkan driver lavapipe\n"
        verify_startup(started + device + ready + app, broken=False, cpu=True)
        for bad in (device + app, ready + app, ready + device + app, device + app + ready,
                    device + b"the Windows driver does not work\n" + ready + app):
            with self.assertRaises(RuntimeError):
                verify_startup(started + bad, broken=False, cpu=True)

        # A CPU wrapped by Venus still took the indirect path.
        with self.assertRaises(RuntimeError):
            verify(log().replace(b"type 2", b"type 4"), local=True, spawned=2)

    def test_service(self):
        verify(log(), local=False, spawned=2)

    def test_angle_sanitizes_device_name(self):
        raw = log(device=b"Virtio-GPU Venus (llvmpipe (LLVM 19.1.7, 256 bits))")
        cleaned = raw.replace(b"19.1.7,", b"19.1.7", 1)
        verify(cleaned, local=False, spawned=2)
        for bad in (cleaned.replace(b"19.1.7", b"18.1.7", 1), cleaned.replace(b"type 2", b"type 4")):
            with self.assertRaises(RuntimeError):
                verify(bad, local=False, spawned=2)

    def test_complete_angle_device_field(self):
        for driver, name in ((b"venus", b"Virtio-GPU Venus (llvmpipe)"), (b"lavapipe", b"llvmpipe")):
            raw = log(driver, name)
            local = driver == b"lavapipe"
            for other in (b"extra " + name, name + b" extra", b"other"):
                bad = raw.replace(name, other, 1)
                if other == b"other":
                    bad = bad.replace(b"model-1.0", name)
                with self.subTest(driver=driver, other=other), self.assertRaises(RuntimeError):
                    verify(bad, local=local, spawned=0 if local else 2)

    def test_local(self):
        raw = log(b"lavapipe", b"llvmpipe (LLVM 19.1.7, 256 bits)")
        verify(raw.replace(b"19.1.7,", b"19.1.7", 1), local=True, spawned=0)

    def test_device_and_rounds(self):
        for bad in (log(b"lavapipe", b"unrelated"), log(b"lavapipe", b"llvmpipe").replace(b"type 4", b"type 2")):
            with self.assertRaises(RuntimeError):
                verify(bad, local=True, spawned=0)
        for bad in (log().replace(b"llvmpipe", b"other", 1), log().replace(b"20 rounds", b"1 rounds")):
            with self.assertRaises(RuntimeError):
                verify(bad, local=False, spawned=2)

    def test_worker_mismatch(self):
        with self.assertRaises(RuntimeError):
            verify(log(), local=False, spawned=0)
        with self.assertRaises(RuntimeError):
            verify(log(b"lavapipe", b"llvmpipe"), local=True, spawned=1)

    def test_both_renderers(self):
        for source in (log().replace(b"Venus", b"other", 1),
                       log().replace(b"Venus (llvmpipe)\" Vulkan", b'wrong" Vulkan'),
                       log().replace(b"ANGLE", b"other"), log(b"lavapipe")):
            with self.subTest(source=source), self.assertRaises(RuntimeError):
                verify(source, local=False, spawned=2)

    def test_incomplete_or_failed_run(self):
        for marker in (b"GLES PASS", b"PROBE PASS", b"AXE_WINDOW_CLOSED 0"):
            for bad in (b"", b"FAIL", marker + b"\n" + marker):
                with self.subTest(marker=marker, bad=bad), self.assertRaises(RuntimeError):
                    verify(log().replace(marker, bad), local=False, spawned=1)
        for end in (b"01\n", b"1\n", b"0"):
            with self.assertRaises(RuntimeError):
                verify(log().split(b"CLOSED ")[0] + b"CLOSED " + end, local=False, spawned=1)
