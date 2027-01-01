# SPDX-License-Identifier: MIT
"""Replay guest events without starting a virtual machine."""
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import Mock, patch

import usb_unplug
import usb_unplug_vm

SUMMARY = b"65536 bytes (64 KiB) copied, 0.10 s\n"
ERROR = b"dd: write error\n" + SUMMARY
EXIT = b"lxe exit: tid=10 parent=2 code=1 waiter=0\n"
REMOVED = b"USB Storage: disk 1 (hd1) removed\n"


class CopyTest(unittest.TestCase):
    def replay(self, events, early=b"", partial=True):
        with tempfile.TemporaryDirectory() as work:
            log = Path(work) / "guest.log"
            log.write_bytes(REMOVED + ERROR + EXIT)
            guest = Mock(log=log, done=rb"lxe exit: tid=\d+ parent=2 code=0 ")

            def append(data):
                with log.open("ab") as stream:
                    stream.write(data)

            def wait(pattern, timeout):
                self.assertRegex(log.read_bytes()[guest.offset:], pattern)
                guest.offset = log.stat().st_size

            guest.enter.side_effect = lambda command: append(b"spawn: '/System/bin/dd' -> T10 (flat)\n" + early)
            guest.send.side_effect = lambda command: append(events) or b"(qemu) "
            guest.wait.side_effect = wait
            with patch.object(usb_unplug, "partial_copy", side_effect=[True, partial]):
                try:
                    return usb_unplug.interrupt_copy(guest, None, 1)
                finally:
                    if early:
                        guest.send.assert_not_called()
                    else:
                        guest.send.assert_called_once_with("device_del old")

    def test_removal_before_or_after_exit(self):
        self.replay(REMOVED + ERROR + EXIT)
        self.replay(ERROR + EXIT + REMOVED)

    def test_reported_bytes_are_separate_from_media_progress(self):
        for count in (0, 65536, 2097152):
            events = ERROR.replace(b"65536 bytes", f"{count} bytes".encode())
            self.assertEqual(self.replay(events + EXIT + REMOVED), count)

    def test_invalid_copy_summary(self):
        for bad in (ERROR.replace(SUMMARY, b""), ERROR + SUMMARY,
                    ERROR.replace(b"65536", b"2097153"), SUMMARY + b"dd: read error\n"):
            with self.subTest(output=bad), self.assertRaises(RuntimeError):
                self.replay(bad + EXIT + REMOVED)

    def test_inconsistent_events(self):
        for events in (ERROR + EXIT.replace(b"tid=10", b"tid=101") + REMOVED,
                       EXIT + REMOVED, REMOVED + ERROR + EXIT.replace(b"code=1", b"code=0"),
                       ERROR + EXIT + REMOVED.replace(b"1", b"2"),
                       ERROR + EXIT + EXIT + REMOVED, REMOVED + EXIT + ERROR):
            with self.subTest(events=events), self.assertRaises((RuntimeError, ValueError)):
                self.replay(events)

    def test_no_unplug_after_failure_or_exit(self):
        for early in (REMOVED, EXIT, ERROR):
            with self.subTest(early=early), self.assertRaises(RuntimeError):
                self.replay(REMOVED + ERROR + EXIT, early=early)

    def test_copy_must_still_be_partial(self):
        with self.assertRaises(RuntimeError):
            self.replay(REMOVED + ERROR + EXIT, partial=False)


class ReplacementTest(unittest.TestCase):
    START = b"spawn: '/System/bin/dd' -> T12 (flat)\n"
    TOTAL = b"2097152 bytes (2 MiB) copied, 0.10 s\n"
    SUCCESS = b"lxe exit: tid=12 parent=2 code=0 "

    def test_replacement_requires_own_complete_dd_summary(self):
        for output in (self.START + self.TOTAL + self.SUCCESS.replace(b"tid=12", b"tid=123"),
                       self.START + self.TOTAL + self.SUCCESS.replace(b"parent=2", b"parent=3"),
                       self.START + self.TOTAL + SUMMARY + self.SUCCESS,
                       self.TOTAL + self.START + self.SUCCESS,
                       self.START + b"buffer 2097152 bytes allocated\n" + self.SUCCESS):
            with self.subTest(output=output), self.assertRaisesRegex(RuntimeError, "replacement copy"):
                self.exchange(self.registration(1), output)

    def test_private_overlay_without_global_snapshot(self):
        with tempfile.TemporaryDirectory() as output:
            args = usb_unplug_vm.parser().parse_args(["--output", output])
            with tempfile.TemporaryDirectory(dir=output) as work:
                disk = Path(work) / "vm.qcow2"
                disk.write_bytes(b"QFI\xfb")
                old, new = Path(work) / "old.img", Path(work) / "new.img"
                old.touch()
                new.touch()
                # Stop the real command builder before it launches QEMU.
                with patch("common_base.check_baseline"), patch("linux_gui.vm_process",
                        side_effect=RuntimeError("stop before boot")) as launch:
                    with self.assertRaisesRegex(RuntimeError, "stop before boot"):
                        usb_unplug_vm.run_guest(args, disk, old, new)
                cmd, = launch.call_args.args
                self.assertNotIn("-snapshot", cmd)
                self.assertEqual(cmd[-4:], usb_unplug_vm.drives(old, new))
                system, = [arg for arg in cmd if ",id=os," in arg]
                self.assertIn(f"file={disk.resolve()}", system.split(","))
                self.assertIn("format=qcow2", system.split(","))
            self.assertTrue((Path(output) / "verify.log").is_file())

    def test_repeated_output_preserves_both_logs_on_failure(self):
        with tempfile.TemporaryDirectory() as output:
            args = usb_unplug_vm.parser().parse_args(["--output", output])
            previous = Path(output) / "verify.log"
            previous.write_bytes(b"first run")
            with tempfile.TemporaryDirectory(dir=output) as work:
                disk = Path(work) / "vm.qcow2"
                old, new = Path(work) / "old.img", Path(work) / "new.img"
                old.touch()
                new.touch()

                def fail(run, *args, **kwargs):
                    (run.output / "verify.log").write_bytes(b"second run")
                    raise RuntimeError("guest stopped")

                with patch.object(usb_unplug_vm, "boot", side_effect=fail):
                    with self.assertRaisesRegex(RuntimeError, "guest stopped"):
                        usb_unplug_vm.run_guest(args, disk, old, new)
            self.assertEqual(previous.read_bytes(), b"first run")
            current, = Path(output).glob("usb-unplug-*/verify.log")
            self.assertEqual(current.read_bytes(), b"second run")

    def test_two_writable_raw_drives(self):
        with tempfile.TemporaryDirectory() as work:
            old, new = Path(work).resolve() / "old.img", Path(work).resolve() / "new.img"
            old.touch()
            new.touch()
            args = usb_unplug_vm.drives(old, new)
        self.assertEqual(args[::2], ["-drive", "-drive"])
        for spec, name, image in zip(args[1::2], ("first", "second"), (old, new)):
            fields = dict(item.split("=", 1) for item in spec.split(","))
            self.assertEqual(fields["id"], name)
            self.assertEqual(fields["file"], str(image))
            self.assertEqual(fields["format"], "raw")
            self.assertEqual(fields["snapshot"], "off")
            self.assertEqual(fields["if"], "none")

    @staticmethod
    def registration(disk):
        name = "sd" + ("a" if disk >= 26 else "") + chr(97 + disk % 26)
        return (f"vfs: /Volumes/disk{disk} has Fat16\n"
                f"[auto-mount] {name} -> /Volumes/disk{disk} (7)\n"
                f"USB Storage: registered as disk {disk} (hd{disk})\n").encode()

    def exchange(self, replacement, output=None):
        with tempfile.TemporaryDirectory() as work:
            log = Path(work) / "guest.log"
            log.write_bytes(self.registration(8))
            guest = Mock(log=log, offset=0, done=rb"lxe exit: tid=\d+ parent=2 code=0 ")
            old = Path(work) / "old.img"
            arrivals = iter([("old", "first", self.registration(1)), ("new", "second", replacement)])

            def plug(command):
                name, drive, data = next(arrivals)
                device, *options = command.split(",")
                self.assertEqual(device, "device_add usb-storage")
                for option in (f"id={name}", f"drive={drive}", "bus=usbx.0", "port=1"):
                    self.assertIn(option, options)
                with log.open("ab") as stream:
                    stream.write(data)
                return b"(qemu) "

            def wait(pattern, timeout):
                self.assertEqual(pattern, usb_unplug.REGISTER)
                data = log.read_bytes()[guest.offset:]
                match = re.search(pattern, data)
                if not match:
                    raise TimeoutError("no fresh registration")
                guest.offset += match.end()
                return data[:match.end()]

            def interrupt(*args):
                # Leave a stale registration after the last consumed event.
                with log.open("ab") as stream:
                    stream.write(REMOVED + self.registration(9))
                return 65536

            guest.send.side_effect = plug
            guest.wait.side_effect = wait
            guest.command.side_effect = [output if output is not None else self.START + self.TOTAL + self.SUCCESS, b""]
            with patch.object(usb_unplug_vm, "interrupt_copy", side_effect=interrupt) as copy:
                try:
                    usb_unplug_vm.exercise(guest, old)
                finally:
                    copy.assert_called_once_with(guest, old, 1)
                    if not replacement:
                        guest.command.assert_not_called()
            return [call.args[0] for call in guest.command.call_args_list]

    def test_replacement_uses_fresh_disk_number(self):
        for number in (1, 12, 26, 31):
            with self.subTest(disk=number):
                copy, sync = self.exchange(self.registration(number))
                folder = f"/Volumes/disk{number}"
                self.assertIn(f"if={folder}/SOURCE.BIN", copy.split())
                self.assertIn(f"of={folder}/COPY.BIN", copy.split())
                self.assertEqual(sync, "sync")

    def rotate(self, replacement, duplicate=False, wrong_remove=False):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            log = folder / "guest.log"
            log.touch()
            guest = Mock(log=log, done=rb"lxe exit: tid=\d+ parent=2 code=0 ")
            guest.command.side_effect = [self.START + self.TOTAL + self.SUCCESS, b""]
            rotation = list(usb_unplug_vm.rotation_media(folder))
            self.assertEqual(len(rotation), 13)
            for image, _ in rotation:
                self.assertEqual(image.stat().st_size, 16 << 20)
            old, new = folder / "old.img", folder / "new.img"
            old.touch()
            new.touch()
            options = usb_unplug_vm.drives(old, new, rotation)
            self.assertEqual(options[::2], ["-drive"] * 15)
            events = [("device_add usb-storage,id=old,drive=first,", self.registration(12))]
            for i, (image, name) in enumerate(rotation):
                self.assertIn(f"id={name},format=raw,file={image.resolve()},", options[5 + 2 * i])
                number = 13 if duplicate else 13 + i
                events.append((f"device_add usb-storage,id={name},drive={name},",
                               f"USB Storage: registered as disk {number} (hd{number})\n".encode()))
                removed = 12 if wrong_remove else number
                events.append((f"device_del {name}",
                               f"USB Storage: disk {removed} (hd{removed}) removed\n".encode()))
            events.append(("device_add usb-storage,id=new,drive=second,", replacement))

            def send(command):
                expected, data = events.pop(0)
                if expected.endswith(","):
                    expected += "bus=usbx.0,port=1,removable=on"
                self.assertEqual(command, expected)
                with log.open("ab") as stream:
                    stream.write(data)
                return b"(qemu) "

            guest.send.side_effect = send
            guest.wait.side_effect = lambda pattern, timeout: self.assertRegex(
                log.read_bytes()[guest.offset:], pattern)
            with patch.object(usb_unplug_vm, "interrupt_copy", return_value=65536):
                try:
                    usb_unplug_vm.exercise(guest, old, rotation)
                except (ValueError, RuntimeError):
                    guest.command.assert_not_called()
                    raise
            self.assertFalse(events)
            self.assertIn("of=/Volumes/disk12/COPY.BIN", guest.command.call_args_list[0].args[0])

    def test_full_rotation_needs_fresh_block_id_on_original_number(self):
        fresh = self.registration(12).replace(b"(7)", b"(21)")
        self.rotate(fresh)
        for bad in (self.registration(12), fresh.replace(b"sdm", b"sdn").replace(b"12", b"13")):
            with self.assertRaisesRegex(RuntimeError, "expected reused disk"):
                self.rotate(bad)
        with self.assertRaisesRegex(RuntimeError, "unexpected intermediate"):
            self.rotate(fresh, duplicate=True)
        with self.assertRaisesRegex(ValueError, "unexpected USB removal"):
            self.rotate(fresh, wrong_remove=True)

    def test_inconsistent_replacement(self):
        valid = self.registration(12)
        for bad in (valid + valid, valid + REMOVED, valid.replace(b"sdm", b"sdb")):
            with self.subTest(log=bad), self.assertRaises(ValueError):
                self.exchange(bad)

    def test_stale_registration_does_not_authorize_copy(self):
        with self.assertRaisesRegex(TimeoutError, "no fresh registration"):
            self.exchange(b"")


if __name__ == "__main__":
    unittest.main()
