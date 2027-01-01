"""Check shell history based retries without booting a guest."""
import unittest
from unittest.mock import Mock, call, patch

from run import Guest


COMMAND = "lxe run /opt/linux_hard_link keep /var/tmp keep"


def commit(path, size, dirty=False):
    return (f"[123] [exfat-commit] path={path} size={size} "
            f"entry_dirty={str(dirty).lower()} durable=true\r\n").encode()


def save(before, after, interleaved=b""):
    return (commit("/.anysh_history", before)
            + interleaved
            + commit("/.copy-17873-0", 0)
            + commit("/.copy-17873-0", after, True))


def exited(status, program="lxe"):
    return f"spawn: '/System/bin/{program}' -> T42 (flat)\nlxe exit: tid=42 parent=17873 code={status} waiter=0\r\n".encode()


class CommandHistory(unittest.TestCase):
    def setUp(self):
        sleep = patch("run.time.sleep")
        sleep.start()
        self.addCleanup(sleep.stop)
        self.guest = Guest.__new__(Guest)
        self.guest.offset = 0
        self.guest.log = Mock()
        self.guest.log.stat.return_value.st_size = 0
        self.guest.done = rb"lxe exit: tid=\d+ parent=17873 code=0 "
        self.guest.history = 6732
        self.guest.enter = Mock()
        self.guest.wait = Mock()

    def test_atomic_save_detects_extra_key_and_tracks_retry(self):
        # The old history size belongs to this command, even when the last
        # observed size was one command behind.
        self.guest.wait.side_effect = [save(6774, 6823) + exited(1),
                                       save(6823, 6871) + exited(0)]
        self.guest.command(COMMAND)
        self.assertEqual(self.guest.enter.call_args_list, [call(COMMAND)] * 2)
        self.assertEqual(self.guest.history, 6871)

    def test_direct_save(self):
        self.guest.wait.side_effect = [commit("/.anysh_history", 6781, True) + exited(1),
                                       commit("/.anysh_history", 6829, True) + exited(0)]
        self.guest.command(COMMAND)
        self.assertEqual(self.guest.enter.call_count, 2)
        self.assertEqual(self.guest.history, 6829)

    def test_real_failure_is_not_retried(self):
        self.guest.wait.side_effect = [save(6774, 6822) + exited(1)]
        with self.assertRaisesRegex(RuntimeError, "returned 1"):
            self.guest.command(COMMAND)
        self.guest.enter.assert_called_once_with(COMMAND)
        self.assertEqual(self.guest.history, 6822)

    def test_unrelated_copies_do_not_trigger_retry(self):
        interleaved = (commit("/.copy-178730-0", 100, True)
                       + commit("/tmp/.copy-17873-0", 200, True))
        later = commit("/.copy-17873-1", 7500, True)
        self.guest.wait.side_effect = [save(6774, 6822, interleaved) + later + exited(1)]
        with self.assertRaisesRegex(RuntimeError, "returned 1"):
            self.guest.command(COMMAND)
        self.guest.enter.assert_called_once_with(COMMAND)
        self.assertEqual(self.guest.history, 6822)

    def test_direct_write_does_not_claim_a_later_copy(self):
        out = commit("/.anysh_history", 6780, True) + commit("/.copy-17873-0", 9000, True)
        self.guest.wait.side_effect = [out + exited(1)]
        with self.assertRaisesRegex(RuntimeError, "returned 1"):
            self.guest.command(COMMAND)
        self.guest.enter.assert_called_once_with(COMMAND)
        self.assertEqual(self.guest.history, 6780)

    def test_utf8_bytes_are_not_extra_keys(self):
        command = "ls /tmp/ä"
        self.guest.wait.side_effect = [save(6774, 6785) + exited(1, "ls")]
        with self.assertRaisesRegex(RuntimeError, "returned 1"):
            self.guest.command(command)
        self.guest.enter.assert_called_once_with(command)
        self.assertEqual(self.guest.history, 6785)


if __name__ == "__main__":
    unittest.main()
