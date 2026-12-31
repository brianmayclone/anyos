"""Reject partial, duplicate and failed LXE model results."""
import unittest

from models import verify


LOG = b"""spawn: '/System/var/lxe/rootfs/opt/monitor' -> T50 (elf64)
test first ... [1] lxe fork-child: tid=51 returning rax=0
[1] lxe exit: tid=51 parent=50 code=0 waiter=0
ok
test second ... [2] lxe fork-child: tid=52 returning rax=0
[2] lxe exit: tid=52 parent=50 code=0 waiter=0
ok
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
[3] lxe exit: tid=50 parent=1 code=0 waiter=0
"""


class ModelLog(unittest.TestCase):
    def test_delayed_exit_inside_summary(self):
        exit_line = b"[2] lxe exit: tid=52 parent=50 code=0 waiter=0 children_killed=0\r\n"
        data = LOG.replace(b"[2] lxe exit: tid=52 parent=50 code=0 waiter=0\n", b"")
        data = data.replace(b"filtered out;", b"filtered out" + exit_line + b";")
        names = [b"first", b"second"]
        self.assertEqual(verify(data, "monitor", names), b"50")
        for changed in [b"", exit_line * 2, exit_line.replace(b"code=0", b"code=1"),
                        exit_line.replace(b"tid=52", b"tid=53"), exit_line.replace(b"parent=50", b"parent=5"),
                        exit_line.replace(b"killed=0", b"killed=1")]:
            with self.subTest(change=changed), self.assertRaises(RuntimeError):
                verify(data.replace(exit_line, changed), "monitor", names)

    def test_filesystem_commit_before_newline(self):
        record = b"[2] [exfat-commit] path=/System/logs/system.log size=123 entry_dirty=true durable=true\r\n"
        names = [b"first", b"second"]
        for before, after in [(b"ok", b"\n"), (b"filtered", b" out;")]:
            data = LOG.replace(before + after, before + record + after, 1)
            self.assertEqual(verify(data, "monitor", names), b"50")
            for bad in [b"FAILED", record.rstrip(), record.replace(b"durable=true", b"FAILED")]:
                with self.subTest(change=bad), self.assertRaises(RuntimeError):
                    verify(data.replace(record, bad), "monitor", names)

    def test_guest_results(self):
        names = [b"first", b"second"]
        self.assertEqual(verify(LOG, "monitor", names), b"50")
        for old, new in [
            (b"second", b"first"),
            (b"tid=52", b"tid=51"),
            (b"parent=50 code=0", b"parent=50 code=1"),
            (b"parent=1 code=0", b"parent=1 code=1"),
            (b"parent=50", b"parent=5"),
            (b"ok\n", b"FAILED\n"),
            (b"2 passed", b"12 passed"),
            (b"0 ignored", b"1 ignored"),
            (b"test second", b"lxe exit: tid=53 parent=50 code=1 waiter=0\ntest second"),
            (b"test result:", b"test result: FAILED\ntest result:"),
        ]:
            with self.subTest(change=new), self.assertRaises(RuntimeError):
                verify(LOG.replace(old, new, 1), "monitor", names)


if __name__ == "__main__":
    unittest.main()
