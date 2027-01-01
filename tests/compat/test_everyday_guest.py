"""Check persistence and login handling for the Everyday 80 series.

Only qemu-img operates on the tiny test disks. No guest is booted.
"""
from io import StringIO
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import Mock, call, patch

import everyday_guest as runner


class SeriesTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.out = self.root / "sample"
        self.out.mkdir()
        self.base = self.make_base("base.qcow2")
        self.disk = runner.overlay(self.out, self.base)
        self.marker = self.out / "checkpoint"

    def make_base(self, name):
        image = self.root / name
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", image, "1M"], check=True)
        image.chmod(0o444)
        return image

    def change_disk(self, size):
        subprocess.run(["qemu-img", "resize", "-q", "-f", "qcow2", self.disk, size], check=True)

    def test_reuse_keeps_changes(self):
        self.change_disk("2M")
        expected = self.disk.read_bytes()
        reopened = runner.overlay(self.out, self.base)
        self.assertEqual(reopened, self.disk)
        self.assertEqual(reopened.read_bytes(), expected)
        self.assertEqual(runner.backing(reopened), self.base)

    def test_base_change_rejected(self):
        other = self.make_base("other.qcow2")
        with self.assertRaises(ValueError):
            runner.overlay(self.out, other)
        self.assertEqual(runner.overlay(self.out, self.base), self.disk)

    def test_missing_disk_is_not_recreated(self):
        record = self.out / "base.json"
        original = record.read_bytes()
        self.disk.unlink()
        with self.assertRaises(ValueError):
            runner.overlay(self.out, self.base)
        self.assertFalse(self.disk.exists())
        self.assertEqual(record.read_bytes(), original)

    def test_absent_or_invalid_marker_does_not_save(self):
        runner.checkpoint(self.out, self.disk)
        for tag in ("", "0", "11", "90"):
            with self.subTest(tag=tag):
                self.marker.write_text(tag)
                with self.assertRaises(ValueError):
                    runner.checkpoint(self.out, self.disk)
                self.assertEqual(self.marker.read_text(), tag)
        self.assertFalse(list(self.out.glob("save*.qcow2")))

    def test_retry_after_copy_keeps_previous_checkpoint(self):
        self.marker.write_text("10")
        runner.checkpoint(self.out, self.disk)
        previous = self.disk.read_bytes()
        self.change_disk("3M")
        self.marker.write_text("20")
        replace = Path.replace

        def interrupt_after_copy(path, target):
            replace(path, target)
            if target.suffix == ".qcow2":
                raise InterruptedError

        with patch.object(Path, "replace", interrupt_after_copy):
            with self.assertRaises(InterruptedError):
                runner.checkpoint(self.out, self.disk)
        runner.checkpoint(self.out, self.disk)
        self.assertCountEqual([p.read_bytes() for p in self.out.glob("save*.qcow2")],
                              [previous, self.disk.read_bytes()])

    def test_only_two_latest_checkpoints_survive(self):
        versions = []
        for n in (1, 3, 4):
            self.change_disk(f"{n+1}M")
            self.marker.write_text(f"{10*n}\n")
            runner.checkpoint(self.out, self.disk)
            self.assertFalse(self.marker.exists())
            versions.append(self.disk.read_bytes())
            saves = list(self.out.glob("save*.qcow2"))
            self.assertCountEqual([path.read_bytes() for path in saves], versions[-2:])

    @patch.object(runner, "boot")
    def test_orphan_evidence_blocks_boot(self, boot):
        for name in ("verify-desktop.png", "verify-item.png", "verify.ppm", "verify.log"):
            with self.subTest(name=name):
                image = self.out / name
                image.write_bytes(b"old")
                with self.assertRaises(ValueError):
                    runner.run_guest(self.out, self.disk, "synthetic")
                boot.assert_not_called()
                self.assertEqual(image.read_bytes(), b"old")
                image.unlink()

    @patch.object(runner.time, "sleep")
    def test_unique_shots_per_boot(self, sleep):
        guest = Mock()
        guest.process.poll.side_effect = [None] * 4 + [0]
        stream = StringIO("shot desktop\nshot one\nshot one\nshot two\n")
        runner.drive(guest, Mock(), stream, "synthetic")
        self.assertEqual(guest.screenshot.call_args_list,
                         [call("desktop"), call("one"), call("two")])

    @patch.object(runner.time, "sleep")
    def test_typing_preserves_guest_pacing_before_focus_change(self, sleep):
        for delay in (.105, .18):
            with self.subTest(delay=delay):
                guest = Mock(delay=delay)
                guest.process.poll.side_effect = [None, None, 0]
                actions = []
                guest.text.side_effect = lambda text: actions.append((text, guest.delay))
                mouse = Mock(side_effect=lambda pos, *events: actions.append(pos))
                runner.drive(guest, mouse, StringIO("text example.invalid\nclick 736 255\n"),
                             "synthetic")
                self.assertEqual(actions, [("example.invalid", delay), (736, 255)])

    def test_only_the_shaded_menu_bar_is_an_approval(self):
        def screen(signs, bar=(20, 22, 28), rest=(255, 255, 255)):
            row = bytes(signs) * 30 + bytes(bar) * 34
            return b"P6\n64 64\n255\n" + row * 2 + bytes(rest) * 64 * 62
        self.assertTrue(runner.approval_open(screen((112, 114, 120))))
        for signs, bar in (((255, 255, 255), (20, 22, 28)), ((112, 114, 120), (200, 200, 200)),
                           ((112, 112, 112), (20, 22, 28)), ((0, 0, 0), (0, 0, 0))):
            self.assertFalse(runner.approval_open(screen(signs, bar)))
        with self.assertRaises(ValueError):
            runner.approval_open(screen((112, 114, 120))[:-1])

    @patch.object(runner, "approval_shown", return_value=False)
    @patch.object(runner.time, "sleep")
    def test_confirm_types_nothing_without_the_dialog(self, sleep, shown):
        guest = Mock()
        guest.process.poll.side_effect = [None, 0]
        runner.drive(guest, Mock(), StringIO("confirm\n"), "synthetic test")
        guest.enter.assert_not_called()

    @patch.object(runner, "approval_shown", return_value=True)
    @patch.object(runner.time, "sleep")
    def test_confirm_types_the_login_and_hides_it_on_failure(self, sleep, shown):
        guest = Mock()
        guest.process.poll.side_effect = [None, 0]
        runner.drive(guest, Mock(), StringIO("confirm\n"), "synthetic test")
        guest.enter.assert_called_once_with("synthetic test")
        guest.enter.side_effect = ValueError("synthetic test")
        guest.process.poll.side_effect = [None, 0]
        with self.assertRaises(RuntimeError) as failure:
            runner.drive(guest, Mock(), StringIO("confirm\n"), "synthetic test")
        self.assertNotIn("synthetic test", str(failure.exception))

    def test_finish_marker_prevents_another_boot(self):
        login = self.root / "synthetic.txt"
        login.write_text("demo\n")
        argv = ["everyday_guest.py", "--base", str(self.base), "--series", self.out.name,
                "--login-file", str(login)]
        (self.out / "finish").touch()
        (self.out / "stopped").touch()
        self.marker.write_text("20")
        with patch.object(runner, "OUTPUT", self.root), patch("sys.argv", argv), \
                patch.dict(os.environ), patch.object(runner, "run_guest") as boot:
            runner.main()
            boot.assert_not_called()
        self.assertFalse(self.marker.exists())
        self.assertEqual(len(list(self.out.glob("save*.qcow2"))), 1)


class LoginTests(unittest.TestCase):
    def test_single_line(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "login"
            path.write_bytes(b"synthetic test\r\n")
            self.assertEqual(runner.read_login(path), "synthetic test")
            for line in (b"", b"two\nlines", b"tab\t", b"\x00"):
                with self.subTest(line=line):
                    path.write_bytes(line)
                    with self.assertRaises(ValueError):
                        runner.read_login(path)

    @patch.object(runner.time, "sleep")
    def test_preview_starts_after_login(self, sleep):
        guest = Mock()
        runner.login(guest, "synthetic test")
        self.assertEqual(guest.key.call_args_list, [call("v"), call("ret")])
        guest.wait_login_ready.assert_called_once_with()
        guest.enter.assert_called_once_with("synthetic test")
        self.assertIn(b"uid=1000", guest.wait.call_args.args[0])
        self.assertEqual(guest.mock_calls[-2:], [call.wait(*guest.wait.call_args.args),
                                                 call.start_preview()])

    @patch.object(runner.time, "sleep")
    def test_login_failure_keeps_preview_off_and_hides_input(self, sleep):
        guest = Mock()
        guest.enter.side_effect = ValueError("synthetic test")
        with self.assertRaises(RuntimeError) as failure:
            runner.login(guest, "synthetic test")
        self.assertNotIn("synthetic test", str(failure.exception))
        guest.start_preview.assert_not_called()


if __name__ == "__main__":
    unittest.main()
