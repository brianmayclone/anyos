"""Check which compatibility test desktops may be published on the LAN."""
import os
from pathlib import Path
import unittest
import tempfile
import threading
import time
from types import SimpleNamespace
from unittest.mock import patch

import vm_preview


class PreviewTests(unittest.TestCase):
    def details(self, path, **env):
        with patch.dict(os.environ, env, clear=True):
            return vm_preview.preview_details(path)

    def test_build_default(self):
        root = Path(vm_preview.__file__).resolve().parents[2]
        self.assertEqual(self.details(root / "build/Office/Setup/verify.log"),
                         {"group": "Office", "name": "Setup"})

    def test_external_log_needs_explicit_label(self):
        path = "/dev/shm/private/verify.log"
        self.assertIsNone(self.details(path))
        self.assertEqual(self.details(path, ANYOS_VM_PREVIEW_LABEL="Surf/YouTube Watch"),
                         {"group": "Surf", "name": "YouTube Watch"})

    def test_spaced_separator(self):
        self.assertEqual(self.details("log", ANYOS_VM_PREVIEW_LABEL="Agent 3 / Steam WXE s6"),
                         {"group": "Agent 3", "name": "Steam WXE s6"})

    def test_disabled_wins(self):
        self.assertIsNone(self.details("log", ANYOS_VM_PREVIEW="0", ANYOS_VM_PREVIEW_LABEL="AXE/Aegis"))

    def test_invalid_labels_fail_closed(self):
        for label in ("", "A", "A/", "A/../secret", "A/name\n", "A/" + "a" * 49,
                      "A /  ", " / Test", "A / ../secret", "A /\nTest", "A / B / C"):
            with self.subTest(label=label):
                self.assertIsNone(self.details("log", ANYOS_VM_PREVIEW_LABEL=label))

    def test_capture_cadence_and_static_frames(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "enabled").touch()
            (root / "watching").touch()
            clock = SimpleNamespace(time=time.time, monotonic=lambda: now)
            now = 0.0
            samples = []
            published = []
            lock = threading.Lock()

            def send(command):
                nonlocal now
                self.assertTrue(lock.locked())
                samples.append(now)
                Path(command.split('"')[1]).write_bytes(b"first" if len(samples) <= 5 else b"changed")
                now += 0.125

            def sleep(delay):
                nonlocal now
                self.assertFalse(lock.locked())
                frame = next(root.glob("*.png"))
                published.append((frame.stat().st_ino, frame.read_bytes()))
                now += delay

            clock.sleep = sleep
            process = SimpleNamespace(poll=lambda: None if len(samples) < 6 else 0)
            guest = SimpleNamespace(process=process, monitor_lock=lock, send=send)
            with patch.object(vm_preview, "time", clock):
                vm_preview.publish(guest, root, {})
            self.assertEqual(samples, [0, .5, 1, 1.5, 2, 2.5])
            self.assertEqual(published[:4], [published[0]] * 4)
            self.assertNotEqual(published[4][0], published[0][0])
            self.assertEqual(published[5][1], b"changed")
            self.assertFalse(list(root.glob("*.png")))


if __name__ == "__main__":
    unittest.main()
