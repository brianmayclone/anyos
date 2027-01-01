"""Exercise command completion on the serial log without a VM."""
from itertools import count
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch

from run import Guest


COMMAND = "lxe run /opt/linux_lock"
HEAD = b"[122] lxe exit: tid=30447 parent=15059 code="
COMMIT = b"[123] [exfat-commit] path=/x size=64 entry_dirty=true durable=false\r\n"
TAIL = b"0 waiter=0 children_killed=0\r\n"


class SerialExit(unittest.TestCase):
    def command(self, first, later=b"", stale=b""):
        with TemporaryDirectory() as directory:
            log = Path(directory) / "serial.log"
            first = b"spawn: '/System/bin/lxe' -> T30447 (flat)\n" + first
            log.write_bytes(stale)
            monitor = Mock()
            monitor.recv.return_value = b"(qemu) "
            guest = Guest(Mock(), monitor, log, False)
            guest.process.poll.return_value = None
            guest.done = rb"lxe exit: tid=\d+ parent=15059 code=0 "
            guest.enter = Mock(side_effect=lambda _: log.write_bytes(stale + first))

            def append(_):
                if later and log.stat().st_size == len(stale + first):
                    with log.open("ab") as stream:
                        stream.write(later)

            with patch("run.time.monotonic", side_effect=count()), patch("run.time.sleep", append):
                try:
                    guest.command(COMMAND, timeout=12)
                finally:
                    if b"KERNEL PANIC" in stale:
                        guest.enter.assert_not_called()
                    else:
                        guest.enter.assert_called_once_with(COMMAND)
                        self.assertEqual(log.read_bytes(), stale + first + later)

    def test_interleaved_exit(self):
        self.command(HEAD + COMMIT + TAIL)

    def test_interrupted_parent(self):
        self.command(HEAD.replace(b"parent", b"par" + COMMIT + b"ent") + TAIL)

    def test_missing_bytes_not_replaced_by_child_status(self):
        child = b"[120] lxe exit: tid=30448 parent=30447 code=" + TAIL
        torn = HEAD.split(b"parent")[0] + b"par[124] [exfat-commit] path=/Sy[125] " + COMMIT
        with self.assertRaisesRegex(TimeoutError, "incomplete.*30447"):
            self.command(child + torn, stale=HEAD + COMMIT + TAIL)

    def test_ambiguous_status(self):
        with self.assertRaisesRegex(TimeoutError, "ambiguous"):
            self.command(HEAD + COMMIT + TAIL + HEAD + COMMIT + b"17" + TAIL[1:])

    def test_torn_failure_never_masked_by_success(self):
        for first, last in [(b"17\n", COMMIT + TAIL), (b"17" + TAIL[1:], TAIL)]:
            with self.subTest(first=first), self.assertRaisesRegex(TimeoutError, "ambiguous"):
                self.command(HEAD + COMMIT + first + HEAD + last)

    def test_unread_success_from_previous_command(self):
        with self.assertRaisesRegex(RuntimeError, "returned 17"):
            self.command(HEAD + b"17" + TAIL[1:], stale=HEAD + TAIL)

    def test_unread_panic(self):
        with self.assertRaisesRegex(RuntimeError, "kernel panic"):
            self.command(HEAD + TAIL, stale=b"KERNEL PANIC")

    def test_plain_exit(self):
        self.command(HEAD + TAIL)

    def test_continuation_arrives_in_next_read(self):
        self.command(HEAD + COMMIT, TAIL)

    def test_missing_continuation(self):
        with self.assertRaises(TimeoutError) as error:
            self.command(HEAD + COMMIT)
        self.assertIn("incomplete", str(error.exception))
        self.assertIn("30447", str(error.exception))

    def test_unrelated_parent(self):
        with self.assertRaises(TimeoutError):
            self.command(HEAD.replace(b"15059", b"150590") + COMMIT + TAIL)

    def test_failure_status(self):
        for insert in (b"", COMMIT):
            with self.subTest(insert=insert), self.assertRaisesRegex(RuntimeError, "returned 17"):
                self.command(HEAD + insert + b"17" + TAIL[1:])


if __name__ == "__main__":
    unittest.main()
