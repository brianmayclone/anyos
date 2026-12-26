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

    def test_linked_worktree_requires_public_label(self):
        import subprocess
        with tempfile.TemporaryDirectory() as tmp, patch.dict(
                os.environ, {"XDG_RUNTIME_DIR": tmp}, clear=True):
            main = Path(tmp).resolve() / "source"
            linked = main.parent / "linked"
            def git(*args):
                subprocess.run(["git", *args], check=True, capture_output=True)
            git("init", str(main))
            git("-C", str(main), "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                "commit", "--allow-empty", "-m", "Init")
            git("-C", str(main), "worktree", "add", "--detach", str(linked))
            primary = vm_preview.runtime(main)
            local = vm_preview.runtime(linked)
            primary.mkdir()
            (primary / "enabled").touch()
            with patch.object(vm_preview, "__file__", str(linked / "tests/compat/vm_preview.py")):
                self.assertEqual(vm_preview.publisher_runtime(), local)
                for label in ("bad", "WXE/Blender"):
                    os.environ["ANYOS_VM_PREVIEW_LABEL"] = label
                    self.assertEqual(vm_preview.publisher_runtime(), primary if "/" in label else local)
                with patch.dict(os.environ, {"ANYOS_VM_PREVIEW": "0"}):
                    self.assertEqual(vm_preview.publisher_runtime(), local)
                local.mkdir()
                (local / "enabled").touch()
                self.assertEqual(vm_preview.publisher_runtime(), local)

    def test_external_log_needs_explicit_label(self):
        path = "/dev/shm/private/verify.log"
        self.assertIsNone(self.details(path))
        self.assertEqual(self.details(path, ANYOS_VM_PREVIEW_LABEL="Surf/YouTube Watch"),
                         {"group": "Surf", "name": "YouTube Watch"})

    def test_spaced_separator(self):
        self.assertEqual(self.details("log", ANYOS_VM_PREVIEW_LABEL="Agent 3 / Steam WXE s6"),
                         {"group": "Agent 3", "name": "Steam WXE s6"})

    def test_middle_dot_between_group_and_name(self):
        for label, name in (("WXE · console1", "console1"),
                            ("WXE · PuTTY · dialog", "PuTTY - dialog")):
            with self.subTest(label=label):
                self.assertEqual(self.details("log", ANYOS_VM_PREVIEW_LABEL=label),
                                 {"group": "WXE", "name": name})

    def test_middle_dot_in_explicit_label(self):
        label = "0 A.D./Windows · Acropolis Bay · gpu78"
        self.assertEqual(self.details("log", ANYOS_VM_PREVIEW_LABEL=label),
                         {"group": "0 A.D.", "name": "Windows - Acropolis Bay - gpu78"})

    def test_disabled_wins(self):
        self.assertIsNone(self.details("log", ANYOS_VM_PREVIEW="0", ANYOS_VM_PREVIEW_LABEL="AXE/Aegis"))

    def test_invalid_labels_fail_closed(self):
        for label in ("", "A", "A/", "A/../secret", "A/name\n", "A/" + "a" * 49,
                      "A /  ", " / Test", "A / ../secret", "A /\nTest", "A / B / C",
                      "A · ..", "A · .hidden", "A ·  ", "A·B", "A · " + "b" * 49):
            with self.subTest(label=label):
                self.assertIsNone(self.details("log", ANYOS_VM_PREVIEW_LABEL=label))

    def test_focus_is_scoped_and_expires(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            key = "a" * 20
            (root / "enabled").touch()
            (root / "watching").touch()
            (root / ("b" * 20 + ".focus")).touch()
            lease = root / (key + ".focus")
            clock = SimpleNamespace(time=time.time, monotonic=lambda: 0)
            delays = []
            def sleep(delay):
                delays.append(delay)
                if len(delays) == 1:
                    lease.touch()
                if len(delays) == 2:
                    os.utime(lease, (0, 0))

            clock.sleep = sleep
            process = SimpleNamespace(poll=lambda: None if len(delays) < 3 else 0)
            lock = threading.Lock()
            with lock:
                guest = SimpleNamespace(process=process, monitor_lock=lock)
                with patch.object(vm_preview, "time", clock), patch.object(
                        vm_preview.secrets, "token_hex", return_value=key):
                    vm_preview.publish(guest, root, {})
            self.assertEqual(delays, [.5, 1 / 15, .5])
            self.assertFalse(lease.exists())

    def test_shared_video_encoder_and_monitor_lock(self):
        try:
            import PIL.Image
        except ImportError:
            self.skipTest("Pillow unavailable")
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            key = "a" * 20
            for name in ("enabled", "watching", key + ".focus"):
                (root / name).touch()
            lock = threading.Lock()
            samples = []
            def send(command):
                self.assertTrue(lock.locked())
                target = Path(command.split('"')[1])
                samples.append(target.suffix)
                target.write_bytes(b"P6\n2 2\n255\n" + bytes(12))

            def encode(raw):
                self.assertFalse(lock.locked())
                self.assertTrue(raw.is_file())

            def sleep(_):
                if len(samples) == 2:
                    (root / (key + ".focus")).unlink()

            process = SimpleNamespace(poll=lambda: None if len(samples) < 3 else 0)
            guest = SimpleNamespace(process=process, monitor_lock=lock, send=send)
            with patch.object(vm_preview, "Video") as video, patch.object(
                    vm_preview, "video_available", return_value=True), patch.object(
                    vm_preview.time, "sleep", sleep), patch.object(
                    vm_preview.secrets, "token_hex", return_value=key):
                video.return_value.write.side_effect = encode
                vm_preview.publish(guest, root, {})
                video.assert_called_once_with(root, key)
                self.assertEqual(video.return_value.write.call_count, 2)
                video.return_value.close.assert_called_once()
            self.assertEqual(samples, [".ppm"] * 3)
            self.assertEqual(sorted(f.name for f in root.iterdir()), ["enabled", "watching"])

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
                Path(command.split('"')[1]).write_bytes(b"P6\n1 1\n255\n" + (b"old" if len(samples) <= 5 else b"new"))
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
            self.assertNotEqual(published[5][1], published[0][1])
            self.assertFalse(list(root.glob("*.png")))


if __name__ == "__main__":
    unittest.main()
