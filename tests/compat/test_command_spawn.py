"""Replay a delayed launcher exit while the next shell command starts."""
from itertools import count
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from run import Guest


COMMAND = "live_start stop /System/gfx/order-live"
SPAWN = b"[31121] spawn: '/System/bin/live_start' -> T13985 (flat, 2066 pages, entry=0x8000000)\r\n"
EXIT = b"[31145] lxe exit: tid=13985 parent=13976 code=0 waiter=0 children_killed=0\r\n"
OLD = EXIT.replace(b"tid=13985 ", b"tid=13981 ")


class CommandSpawn(unittest.TestCase):
    def test_late_wxe_exit_before_live_start(self):
        # Excerpt from the graphics card stop test. The probe printed FAIL
        # two seconds before exiting. Its launcher shared the next command's
        # parent. Keep the two reads separate to expose an early return.
        late = (
            b"wxe run: process 13984 exited with 1\n"
            b"[28533] lxe exit: tid=13984 parent=13981 code=1 waiter=13981 children_killed=0\r\n"
            b"[28540] lxe exit: tid=13981 parent=13976 code=1 waiter=0 children_killed=0\r\n"
        )
        current = (
            SPAWN
            + b"[31128] NT display: stopped with 0x0\r\n"
            b"[31135] lxe exit: tid=7 parent=0 code=1 waiter=0 children_killed=0\r\n"
            b"stopped: true\n"
            + EXIT
        )
        output = self.replay(late, current)
        self.assertIn(b"stopped: true", output)
        self.assertIn(b"tid=13985 parent=13976 code=0 ", output)

    def test_late_success_after_spawn_cannot_hide_failure(self):
        with self.assertRaisesRegex(RuntimeError, "returned 17"):
            self.replay(SPAWN + OLD, EXIT.replace(b"code=0 ", b"code=17 "))

    def test_wrong_tid_for_this_parent(self):
        with self.assertRaises(TimeoutError):
            self.replay(SPAWN + EXIT.replace(b"tid=13985 ", b"tid=139850 "))

    def test_right_tid_but_different_parent(self):
        with self.assertRaises(TimeoutError):
            self.replay(SPAWN + EXIT.replace(b"parent=13976 ", b"parent=139760 "))

    def test_no_spawn(self):
        with self.assertRaises(TimeoutError):
            self.replay(EXIT)

    def test_spawn_split_inside_tid(self):
        cut = SPAWN.index(b"T13985") + 4
        output = self.replay(SPAWN[:cut], SPAWN[cut:] + EXIT)
        self.assertIn(SPAWN, output)

    def test_torn_previous_failure_does_not_conflict_with_new_exit(self):
        commit = b"[31140] [exfat-commit] path=/x size=64 entry_dirty=true durable=false\r\n"
        torn = OLD.replace(b"code=0 ", b"code=" + commit + b"17 ")
        output = self.replay(SPAWN + torn + EXIT)
        self.assertIn(b"tid=13985 parent=13976 code=0 ", output)

    def test_other_program_from_same_parent(self):
        with self.assertRaises(TimeoutError):
            self.replay(SPAWN.replace(b"live_start", b"live_start_old") + EXIT)

    def test_wrong_parent_same_executable_then_ours(self):
        foreign = SPAWN.replace(b"T13985", b"T13981")
        self.replay(foreign + OLD.replace(b"parent=13976", b"parent=2") + SPAWN + EXIT)

    def test_old_wxe_message_does_not_supply_expected_status(self):
        current = SPAWN.replace(b"live_start", b"wxe") + EXIT.replace(b"code=0", b"code=1")
        with self.assertRaisesRegex(RuntimeError, "returned 1"):
            self.replay(b"wxe run: process 42 exited with 1\n" + current, command="wxe run /x.exe")

    def test_skipped_wxe_does_not_inherit_old_status(self):
        cmd = "cd /missing && wxe run /x.exe"
        report = SPAWN.replace(b"live_start", b"sh") + EXIT.replace(b"code=0", b"code=1")
        with self.assertRaisesRegex(RuntimeError, "returned 1"):
            self.replay(b"wxe run: process 42 exited with 1\n" + report, command=cmd,
                        typed=cmd + '; /System/bin/sh -c "exit $?"')

    def test_shell_status_after_builtin_and_chain(self):
        report = SPAWN.replace(b"live_start", b"sh") + EXIT.replace(b"code=0", b"code=1")
        for cmd in ("false", "cd /missing && sync", "sync && false"):
            with self.subTest(cmd=cmd):
                before = SPAWN.replace(b"live_start", b"sync").replace(b"T13985", b"T13981") + OLD
                self.replay(before + report, command=cmd, expected=1,
                            typed=cmd + '; /System/bin/sh -c "exit $?"')

    def reject_before_enter(self, command):
        guest = Guest.__new__(Guest)
        guest.done = rb"lxe exit: tid=\d+ parent=13976 code=0 "
        guest._skip_unread = Mock()
        guest.enter = Mock(side_effect=AssertionError("submitted an ambiguous command"))
        with self.assertRaises(ValueError):
            guest.command(command)
        guest.enter.assert_not_called()

    def test_reject_background_before_enter(self):
        for cmd in ("A & B", "A&B"):
            with self.subTest(cmd=cmd):
                self.reject_before_enter(cmd)

    def test_background_without_following_command(self):
        for cmd in ("live_start &", "live_start&"):
            with self.subTest(cmd=cmd):
                output = self.replay(SPAWN + OLD, EXIT, command=cmd)
                self.assertIn(b"tid=13985 parent=13976 code=0 ", output)

    def test_reject_shell_stage_before_enter(self):
        for cmd in ("cd /tmp && sh -c true", "sh -c true; false", '"/System/bin/sh" -c true; false',
                    "/System/bin/SH -c true; false", "helper.sh; sync", "sync || ./helper.sh",
                    "ls | /System/bin/sh"):
            with self.subTest(cmd=cmd):
                self.reject_before_enter(cmd)

    def test_adjacent_redirects_do_not_change_launch_name(self):
        for cmd in ("live_start>out&", "live_start&>out", "live_start<in",
                    "live_start>>out", '"live_start">out', "live_start>out 2>&1"):
            with self.subTest(cmd=cmd):
                self.replay(SPAWN + EXIT, command=cmd)
        self.replay(SPAWN.replace(b"live_start", b"live>start") + EXIT, command='"live>start"')

    def test_redirect_and_quoted_operators_preserve_input(self):
        for cmd in ("live_start 2>&1", 'live_start "&"', "live_start '&'",
                    'live_start --label="a & b"', "live_start --label='a && b'",
                    'live_start "a \'&\' b"', "live_start 'a \"&\" b'"):
            with self.subTest(cmd=cmd):
                self.replay(SPAWN + EXIT, command=cmd)

    def test_quoted_operators_and_blocks(self):
        for cmd in ('/System/bin/sh -c "exit 17"', "sh -c 'a && b'", "sh -c ';'",
                    "for f in x y; do cp $f /tmp; done"):
            with self.subTest(cmd=cmd):
                self.replay(SPAWN.replace(b"live_start", b"sh") + EXIT, command=cmd)

    def test_same_program_while_typing(self):
        with TemporaryDirectory() as directory:
            log = Path(directory) / "serial.log"
            log.touch()
            guest = Guest.__new__(Guest)
            guest.log, guest.offset, guest.history = log, 0, 0
            guest.done = rb"lxe exit: tid=\d+ parent=13976 code=0 "
            guest.process = Mock()
            guest.process.poll.return_value = None
            guest.text = lambda _: log.write_bytes(SPAWN + EXIT)
            def submit(key):
                self.assertEqual(key, "ret")
                with log.open("ab") as stream:
                    stream.write(SPAWN.replace(b"T13985", b"T13981") +
                                 OLD.replace(b"code=0", b"code=17") + b"following")
            guest.key = submit
            with patch("run.time.sleep"):
                out = guest.command(COMMAND, expected_status=17)
            self.assertNotIn(b"T13985", out)
            self.assertTrue(log.read_bytes()[guest.offset:].endswith(b"following"))

    def replay(self, first, later=b"", *, command=COMMAND, expected=None, typed=None):
        with TemporaryDirectory() as directory:
            log = Path(directory) / "serial.log"
            log.touch()
            monitor = Mock()
            monitor.recv.return_value = b"(qemu) "
            guest = Guest(Mock(), monitor, log, False)
            guest.process.poll.return_value = None
            guest.done = rb"lxe exit: tid=\d+ parent=13976 code=0 "
            guest.enter = Mock(side_effect=lambda _: log.write_bytes(first))

            def append(_):
                if log.stat().st_size == len(first) and later:
                    with log.open("ab") as stream:
                        stream.write(later)

            with patch("run.time.monotonic", side_effect=count()), patch("run.time.sleep", append):
                try:
                    return guest.command(command, timeout=12, expected_status=expected)
                finally:
                    guest.enter.assert_called_once_with(typed or command)


if __name__ == "__main__":
    unittest.main()
