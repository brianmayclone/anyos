# SPDX-License-Identifier: MIT
"""Replay USB interruptions and stick selection without a guest or physical media."""
from contextlib import contextmanager, redirect_stdout
from io import StringIO
from pathlib import Path
import socket
import struct
import tempfile
import unittest
from unittest.mock import Mock, patch

import usb_ended

CARD = (b"[9] vfs: /Volumes/disk10 has Fat32\n"
        b"[10] [auto-mount] sdk -> /Volumes/disk10 (3)\n")
STICK = (b"[11] [blockdev] registered: id=4 disk=12 part=None start=0 size=393216\n"
         b"[12] vfs: /Volumes/disk12 has Fat32\n"
         b"[13] [auto-mount] sdm -> /Volumes/disk12 (4)\n"
         b"[14] USB Storage: registered as disk 12 (hd12) controller=Xhci protocol=0x50\n")
REMOVED = b"[15] USB Storage: disk 12 (hd12) removed\n"


DD_START = b"spawn: '/System/bin/dd' -> T57 (flat)\n"


class OthersTest(unittest.TestCase):
    def others(self, openings, *held):
        with tempfile.TemporaryDirectory() as work, redirect_stdout(StringIO()):
            log = Path(work) / "guest.serial"
            log.write_bytes(b"".join(b"[9]   xHCI: lock held %d ms at kernel/src/drivers/../xhci/%s.rs:50\n" % h for h in held))
            return usb_ended.others_go_on(log, openings)

    def test_wait_at_every_opening(self):
        self.assertFalse(self.others(1, (792, b"camera")))
        self.assertFalse(self.others(2, (803, b"iso"), (765, b"iso")))

    def test_host_that_stopped_the_guest_once(self):
        self.assertTrue(self.others(4, (991, b"talk"), (23, b"camera")))
        self.assertTrue(self.others(1))


class StickTest(unittest.TestCase):
    def run_stick(self, data, *, remove=False):
        with tempfile.TemporaryDirectory() as work, patch.object(usb_ended, "cut_off") as cut:
            log = Path(work) / "guest.serial"
            log.write_bytes(data)
            guest = Mock()

            def command(*args, **kwargs):
                if remove:
                    log.write_bytes(data + REMOVED)
                return b"12582912 bytes"

            guest.command.side_effect = command
            try:
                self.assertTrue(usb_ended.stick(Mock(rounds=1), guest, log))
            except ValueError:
                if not remove:
                    cut.assert_not_called()
                    guest.command.assert_not_called()
                else:
                    self.assertEqual(cut.call_count, 1)
                raise
            copies = [call.args[1] for call in cut.call_args_list]
            copies += [call.args[0] for call in guest.command.call_args_list if call.args[0] != "sync"]
            self.assertEqual(len(copies), 4)
            for copy in copies:
                self.assertIn("if=/Volumes/disk12/BIG.BIN ", copy)
                self.assertNotIn("/Volumes/disk10", copy)

    def test_sd_mount_before_usb(self):
        self.run_stick(CARD + STICK)

    def test_reject_wrong_or_stale_media(self):
        for bad in (b"", STICK * 2, STICK + REMOVED, STICK.replace(b"Fat32", b"Fat16"),
                    STICK.replace(b"393216", b"3932160"), STICK.replace(b"id=4", b"id=3"),
                    STICK.replace(b"start=0", b"start=1"), STICK.replace(b"hd12", b"hd13")):
            with self.subTest(data=bad), self.assertRaises(ValueError):
                self.run_stick(CARD + bad)

    def test_removal_stops_retry(self):
        with tempfile.TemporaryDirectory() as work, patch.object(usb_ended.time, "sleep"):
            log = Path(work) / "guest.serial"
            log.write_bytes(STICK)
            guest = Mock(log=log)
            guest.enter.side_effect = lambda _: log.write_bytes(STICK + DD_START)

            def miss(command):
                self.assertEqual(command, "killall -v dd")
                log.write_bytes(STICK + REMOVED)
                return b"No process found: dd\n"

            guest.command.side_effect = miss
            with self.assertRaises(ValueError):
                usb_ended.stick(Mock(rounds=1), guest, log)
            guest.enter.assert_called_once()

    def test_removed_after_read_blocks_write(self):
        with self.assertRaises(ValueError):
            self.run_stick(STICK, remove=True)


class InterruptionTest(unittest.TestCase):
    def setUp(self):
        delay = patch.object(usb_ended.time, "sleep")
        delay.start()
        self.addCleanup(delay.stop)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.log = Path(folder.name) / "guest.serial"
        self.log.write_bytes(b"spawn: '/System/bin/spoold' -> T42 (flat)\n")

    def append(self, data):
        with self.log.open("ab") as stream:
            stream.write(data)

    def test_require_one_fresh_start_before_kill(self):
        self.append(DD_START)
        for data in (b"", DD_START * 2, DD_START.replace(b"/dd'", b"/ddx'")):
            with self.subTest(data=data):
                guest = Mock(log=self.log)
                guest.enter.side_effect = lambda _: self.append(data)
                with self.assertRaisesRegex(RuntimeError, "single new dd"):
                    usb_ended.cut_off(guest, "dd if=test", Mock())
                guest.command.assert_not_called()

    def test_dd_retry_uses_new_tid(self):
        guest = Mock(log=self.log)
        starts = iter([DD_START, DD_START.replace(b"T57", b"T58")])
        guest.enter.side_effect = lambda _: self.append(next(starts))
        guest.command.side_effect = [b"No process found: dd\n", b"Killed dd (tid 58)\n"]
        check = Mock()
        usb_ended.cut_off(guest, "dd if=test", check)
        check.assert_called_once_with()
        guest.command.assert_called_with("killall -v dd")

    def test_failed_or_ambiguous_kill_is_not_a_restart(self):
        for result in (b"Killed 0 process(es)\n", b"Killed 2 process(es)\n",
                       b"Killed 1 process(es)\n" * 2, b"Killed 1 process(es) extra\n",
                       b"Killed spoold (tid 420)\n", b"Killed dd (tid 42)\n",
                       b"Killed spoold (tid 42)\n" * 2,
                       b"Killed spoold (tid 42)\nFailed to kill spoold (tid 43)\n",
                       b"Killed dd (tid 57) extra\n"):
            with self.subTest(result=result):
                guest = Mock(log=self.log)
                guest.enter.side_effect = lambda _: self.append(DD_START)
                guest.wait.return_value = b"T42 USED it\n"
                guest.command.side_effect = [result] * 2
                with self.assertRaises(RuntimeError):
                    usb_ended.rounds(Mock(rounds=1), guest, self.log, "spoold", None)
                guest.enter.assert_not_called()
                with self.assertRaises(RuntimeError):
                    usb_ended.cut_off(guest, "dd if=test", Mock())

    def test_missing_process_is_bounded(self):
        guest = Mock()
        guest.wait.return_value = b"T42 USED it\n"
        guest.command.side_effect = [b"No process found: spoold\n"] * 5
        with self.assertRaisesRegex(RuntimeError, "spoold"):
            usb_ended.rounds(Mock(rounds=1), guest, self.log, "spoold", None)
        self.assertEqual(guest.command.call_count, 5)
        guest.enter.assert_not_called()

    def test_retry_after_mistyped_name(self):
        guest = Mock()
        guest.wait.side_effect = [b"T42 USED it\n", b"T43 USED it\r\n"]
        guest.command.side_effect = [b"No process found: spooold\n",
                                     b"output\nKilled spoold (tid 42)\r\n"]
        guest.enter.side_effect = lambda _: self.append(b"spawn: '/System/bin/spoold' -> T43 (flat)\n")
        self.assertTrue(usb_ended.rounds(Mock(rounds=1), guest, self.log, "spoold", None))
        guest.enter.assert_called_once_with("/System/bin/spoold &")

    def test_previous_printer_cannot_confirm_last_restart(self):
        guest = Mock()
        guest.wait.return_value = b"T42 USED it\n"
        guest.command.return_value = b"Killed spoold (tid 42)\n"
        guest.enter.side_effect = lambda _: self.append(b"spawn: '/System/bin/spoold' -> T43 (flat)\n")
        with self.assertRaisesRegex(RuntimeError, "device use by spoold T43"):
            usb_ended.rounds(Mock(rounds=1), guest, self.log, "spoold", None)

    def test_camera_success_requires_exact_tid(self):
        self.append(b"spawn: '/System/bin/latecam' -> T43 (flat)\n")
        guest = Mock()
        for result in (b"USED it\n", b"T430 USED it\n", b"T43 USED it extra\n"):
            guest.wait.return_value = result
            with self.subTest(result=result), self.assertRaisesRegex(RuntimeError, "latecam T43"):
                usb_ended.wait_used(guest, self.log, 0, "latecam")
        guest.wait.return_value = b"output\nT43 USED it\n"
        self.assertEqual(usb_ended.wait_used(guest, self.log, 0, "latecam"), 43)

    def test_no_empty_runs(self):
        for count in ("0", "-1"):
            with patch.object(usb_ended.sys, "argv", ["usb_ended", "printer", "--rounds", count]), \
                    patch.object(usb_ended.sys, "stderr", StringIO()), \
                    patch.object(usb_ended, "make_disk") as prepare, self.assertRaises(SystemExit):
                usb_ended.main()
            prepare.assert_not_called()


class PrintWindowTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.log = Path(folder.name) / "guest.serial"
        self.log.write_bytes(b"Killed spoold (tid 42)\n")
        self.printer = usb_ended.Printer(Mock())
        self.guest = usb_ended.Guest.__new__(usb_ended.Guest)
        self.guest.log = self.log
        self.guest.process = Mock(**{"poll.return_value": None})
        self.guest.offset = 0
        self.guest.done = rb"lxe exit: tid=\d+ parent=31 code=0 "
        self.guest.text = Mock()
        self.guest.key = self.finish
        self.exit_tid = 33
        self.next_block = 7
        self.reply = b"Killed spoold (tid 42)\n"

    def finish(self, key):
        self.assertEqual(key, "ret")
        self.guest.text.assert_called_once_with("killall -v spoold")
        self.assertEqual(self.printer.active, 7)
        with self.log.open("ab") as stream:
            stream.write(b"spawn: '/System/bin/killall' -> T33 (flat)\n")
            stream.write(self.reply)
            stream.write(b"lxe exit: tid=%d parent=31 code=0 waiter=0\n" % self.exit_tid)
        self.printer.active = self.next_block

    def interrupt(self):
        self.printer.active = 6

        def receive(predicate, timeout):
            self.assertFalse(predicate())
            self.printer.active = None
            self.assertFalse(predicate())
            self.printer.active = 7
            return predicate()

        with patch.object(self.printer.changed, "wait_for", side_effect=receive):
            return usb_ended.ended_one(self.guest, "spoold", 42, self.printer)

    def test_same_block_through_exit(self):
        self.assertTrue(self.interrupt())

    def test_reply_before_exit(self):
        self.next_block = None
        with self.assertRaisesRegex(RuntimeError, "no longer pending"):
            self.interrupt()

    def test_next_block_before_exit(self):
        self.next_block = 8
        with self.assertRaisesRegex(RuntimeError, "no longer pending"):
            self.interrupt()

    def test_another_shell_child(self):
        self.exit_tid = 331
        with self.assertRaisesRegex(RuntimeError, "exit of killall"):
            self.interrupt()

    def test_stale_success(self):
        self.reply = b""
        with self.assertRaisesRegex(RuntimeError, "expected only"):
            self.interrupt()

    def test_active_only_until_reply(self):
        events = []
        self.printer.send = lambda *_: events.append(("reply", self.printer.active))
        with patch.object(usb_ended.time, "sleep", lambda _: events.append(("delay", self.printer.active))):
            self.printer.message(usb_ended.BULK, 123, bytes(10 + 4096))
        self.assertEqual(events, [("delay", 1), ("reply", None)])


class WireTest(unittest.TestCase):
    def setUp(self):
        listener = socket.socket(socket.AF_UNIX)
        self.addCleanup(listener.close)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.address = str(Path(folder.name) / "device")
        listener.bind(self.address)
        listener.listen()
        self.device = Mock()
        self.wire = usb_ended.Wire(listener, lambda sock: self.device)
        self.header = struct.pack("<III", usb_ended.HELLO, 3, 10)

    def transfer(self, packet, closing=True):
        with self.wire, socket.socket(socket.AF_UNIX) as peer:
            peer.connect(self.address)
            if closing:
                self.wire.closing.set()
            peer.sendall(packet)

    def test_complete_messages_before_shutdown(self):
        self.transfer(self.header + b"abc" + struct.pack("<IIQ", usb_ended.BULK, 1, 2**40) + b"x")
        self.assertFalse(self.wire.is_alive())
        self.assertEqual(self.device.message.call_count, 2)
        self.device.message.assert_called_with(usb_ended.BULK, 2**40, b"x")

    def test_short_header(self):
        with self.assertRaises(RuntimeError) as caught:
            self.transfer(self.header[:5])
        self.assertIsInstance(caught.exception.__cause__, struct.error)

    def test_short_body_never_reaches_device(self):
        with self.assertRaises(RuntimeError) as caught:
            self.transfer(self.header + b"ab")
        self.assertIsInstance(caught.exception.__cause__, EOFError)
        self.device.message.assert_not_called()

    def test_device_failure_survives_shutdown(self):
        self.device.message.side_effect = ValueError("invalid transfer")
        with self.assertRaises(RuntimeError) as caught:
            self.transfer(self.header + b"abc")
        self.assertIsInstance(caught.exception.__cause__, ValueError)

    def test_early_eof(self):
        with self.assertRaises(RuntimeError) as caught:
            self.transfer(self.header + b"abc", closing=False)
        self.assertIsInstance(caught.exception.__cause__, EOFError)

    def test_early_broken_pipe(self):
        self.device.message.side_effect = BrokenPipeError()
        with self.assertRaises(RuntimeError) as caught:
            self.transfer(self.header + b"abc", closing=False)
        self.assertIsInstance(caught.exception.__cause__, BrokenPipeError)

    def test_delayed_reply_at_shutdown(self):
        self.device.message.side_effect = BrokenPipeError()
        self.transfer(self.header + b"abc")
        self.device.message.assert_called_once()

    def test_no_connection_preserves_boot_error(self):
        with self.assertRaisesRegex(ValueError, "boot"):
            with self.wire:
                raise ValueError("boot")
        self.assertFalse(self.wire.is_alive())


class CleanupTest(unittest.TestCase):
    def setUp(self):
        # Simulated pass and failure lines must not look like guest evidence.
        capture = redirect_stdout(StringIO())
        capture.__enter__()
        self.addCleanup(capture.__exit__, None, None, None)

    def test_partial_overlay_on_setup_failure(self):
        def fail(args, folder, *rest, **kwargs):
            (folder / "vm.qcow2").touch()
            raise RuntimeError("setup failed")

        with tempfile.TemporaryDirectory() as output, \
                patch.object(usb_ended.sys, "argv", ["usb_ended", "stick", "--work", output]), \
                patch.object(usb_ended, "make_disk", side_effect=fail):
            with self.assertRaisesRegex(RuntimeError, "setup failed"):
                usb_ended.main()
            self.assertFalse(list(Path(output).rglob("vm.qcow2")))

    def test_guest_stops_before_cleanup_and_log_survives(self):
        for failure in ("monitor", "login", "transfer", "damage", "inspection", "none"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as output:
                self.check_exit(Path(output), failure)

    def test_errors_at_shutdown_override_success(self):
        for marker in (b"KERNEL PANIC", b"panicked at kernel/src/", b"Thread Crash Report",
                       b"EXCEPTION:", b"HEAP_LOCK TIMEOUT", b"vfs-writeerr", b"DAMAGED"):
            with self.subTest(marker=marker), tempfile.TemporaryDirectory() as output:
                self.check_exit(Path(output), "late", late=b"\n" + marker + b"\n")

    def check_exit(self, output, failure, late=b""):
        stopped = []

        def prepare(args, folder, *rest, **kwargs):
            disk = folder / "vm.qcow2"
            disk.touch()
            return disk

        @contextmanager
        def process(command):
            disk, = output.rglob("vm.qcow2")
            stick = disk.with_name("stick.img")
            monitor = next(arg for arg in command if arg.startswith("unix:") and "/monitor," in arg)
            if failure != "monitor":
                Path(monitor[5:].split(",")[0]).touch()
            disk.parent.parent.joinpath("guest.serial").write_bytes(
                b"DAMAGED" if failure == "damage" else b"diagnostic")
            try:
                yield Mock(**{"poll.return_value": None})
            finally:
                self.assertTrue(disk.exists() and stick.exists())
                if late:
                    with (disk.parent.parent / "guest.serial").open("ab") as stream:
                        stream.write(late)
                stopped.append(True)

        def inspect(*args):
            self.assertTrue(stopped)
            self.assertTrue(args[0].exists())
            if failure == "inspection":
                raise ValueError("inspection")
            return True

        guest = Mock()
        if failure == "login":
            guest.login.side_effect = TimeoutError("login")
        with patch.object(usb_ended.sys, "argv", ["usb_ended", "stick", "--work", str(output)]), \
                patch.object(usb_ended, "make_disk", side_effect=prepare), \
                patch.object(usb_ended, "vm_process", process), \
                patch.object(usb_ended.socket, "socket"), patch.object(usb_ended.time, "sleep"), \
                patch.object(usb_ended, "Guest", return_value=guest), \
                patch.object(usb_ended.subprocess, "run"), patch.object(usb_ended, "add"), \
                patch.object(usb_ended.os, "urandom", return_value=b"data"), \
                patch.object(usb_ended, "stick", return_value=failure != "transfer"), \
                patch.object(usb_ended, "intact", side_effect=inspect):
            if failure in ("monitor", "login"):
                with self.assertRaises(TimeoutError):
                    usb_ended.main()
            elif failure == "inspection":
                with self.assertRaisesRegex(ValueError, "inspection"):
                    usb_ended.main()
            else:
                self.assertEqual(usb_ended.main(), failure != "none")
        self.assertEqual(stopped, [True])
        log, = output.rglob("guest.serial")
        self.assertEqual(log.read_bytes(), b"DAMAGED" if failure == "damage" else b"diagnostic" + late)
        self.assertEqual(list(log.parent.iterdir()), [log])


if __name__ == "__main__":
    unittest.main()
