"""Check LXE copy measurements without starting a guest."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fs2789 import elapsed_ns, pairs

SPAWN = b"[100] spawn: '/System/var/lxe/rootfs/opt/fs2789' -> T42 (elf64, test)\r\n"
BEGIN = b"FS2789 BEGIN read n=1024 block=65536\n"
END = b"FS2789 END read start_ns=105000000 end_ns=155000000 elapsed_ns=50000000 PASS\n"
EXIT = b"[201] lxe exit: tid=42 parent=41 code=0 waiter=41 children_killed=0\r\n"
LOG = SPAWN + BEGIN + END + EXIT


class Measurement(unittest.TestCase):
    def test_guest_modes_and_unrelated_exit(self):
        for mode, block in (("read", b"65536"), ("write", b"65536"), ("small", b"4096")):
            log = LOG.replace(b"read", mode.encode()).replace(b"65536", block)
            self.assertEqual(elapsed_ns(EXIT.replace(b"42", b"421") + log, mode), 50000000)

    def test_missing_duplicate_or_out_of_order(self):
        for line in (SPAWN, BEGIN, END, EXIT):
            for count in (0, 2):
                with self.subTest(line=line, count=count), self.assertRaises(ValueError):
                    elapsed_ns(LOG.replace(line, line * count), "read")
        for log in (BEGIN + SPAWN + END + EXIT, SPAWN + END + BEGIN + EXIT, SPAWN + BEGIN + EXIT + END):
            with self.subTest(log=log), self.assertRaises(ValueError):
                elapsed_ns(log, "read")

    def test_invalid_run(self):
        for old, new in ((b"/opt/", b"/tmp/"), (b"tid=42", b"tid=421"),
                         (b"code=0", b"code=1"), (b"PASS", b"FAIL"),
                         (b"n=1024", b"n=8"), (b"65536", b"4096"),
                         (b"50000000", b"50000001"), (b"END read", b"END write")):
            with self.subTest(old=old), self.assertRaises(ValueError):
                elapsed_ns(LOG.replace(old, new), "read")
        with self.assertRaises(ValueError):
            elapsed_ns(LOG, "write")
        with self.assertRaises(ValueError):
            elapsed_ns(LOG.replace(b"155000000", b"105000000").replace(b"50000000", b"0"), "read")
        for diagnostic in (b"SPIN TIMEOUT", b"KERNEL PANIC", b"NVMe: no answer for 30 s",
                           b"NVMe: no interrupts for queue 1", b"FS2789 FAIL line=50 errno=5"):
            with self.subTest(diagnostic=diagnostic), self.assertRaises(ValueError):
                elapsed_ns(LOG + diagnostic + b"\n", "read")


RUNS = list(zip("ABBAAB", [s * 1_000_000_000 for s in (2, 1, 4, 2, 4, 4)]))


class Comparison(unittest.TestCase):
    def test_b_first_and_gain_direction(self):
        for mode in ("read", "write"):
            self.assertEqual(pairs(mode, RUNS), [(32, 64, 100), (32, 16, -50), (16, 16, 0)])
            self.assertEqual(pairs(mode, RUNS + RUNS[2:4])[3], (32, 16, -50))
        self.assertEqual(pairs("small", RUNS),
                         [(2000, 1000, 50), (2000, 4000, -100), (4000, 4000, 0)])

    def test_copied_logs_are_one_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            files = []
            for index, (side, _) in enumerate(RUNS):
                path = Path(tmp) / side / f"{index}.log"
                path.parent.mkdir(exist_ok=True)
                path.write_bytes(LOG.replace(b"42", str(index + 1).encode()))
                files.append(path)
            cmd = [sys.executable, "-B", Path(__file__).with_name("fs2789.py"), "read", *files]
            self.assertIn(b"median A=1280.000 B=1280.000", subprocess.check_output(cmd))
            files[-1].write_bytes(files[0].read_bytes())
            result = subprocess.run(cmd, capture_output=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn(b"repeated log file", result.stderr)
            self.assertFalse(result.stdout)

    def test_invalid_series(self):
        for runs in (RUNS[:4], RUNS + RUNS[:1], RUNS[:2] * 3, RUNS[::-1], [("X", 1)] + RUNS[1:]):
            with self.subTest(runs=runs), self.assertRaises(ValueError):
                pairs("read", runs)
        for value in (0, -1, 1.5, True):
            with self.subTest(value=value), self.assertRaises(ValueError):
                pairs("small", RUNS[:-1] + [("B", value)])
        with self.assertRaises(ValueError):
            pairs("unknown", RUNS)


if __name__ == "__main__":
    unittest.main()
