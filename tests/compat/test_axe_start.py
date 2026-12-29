import unittest

from axe_start import startup_ns


SPAWN = b"spawn: '/System/bin/axe' -> T123 "
PREPARED = b"AXE_PREPARED\nAXE_BIND org.anyos.axe.orbit 30 ms\n"
READY = b"AXE_WINDOW_READY 420x629\n"
CLOSED = b"AXE_WINDOW_CLOSED 0\n"


def measure(*blocks):
    log = b""
    timings = []
    for data, timestamp in blocks:
        log += data
        timings.append((len(log), timestamp))
    return startup_ns(log, timings)


class StartupTest(unittest.TestCase):
    def test_split_markers_use_last_byte(self):
        elapsed = measure(
            (b"[12] " + SPAWN[:-1], 100),
            (SPAWN[-1:] + b"(flat)\r\n", 130),
            (PREPARED[:4], 150),
            (PREPARED[4:] + READY[:-1], 180),
            (READY[-1:] + CLOSED[:6], 201),
            (CLOSED[6:], 260),
        )
        self.assertEqual(elapsed, 71)

    def test_same_block(self):
        with self.assertRaises(ValueError):
            measure((SPAWN + b"\n" + PREPARED + READY, 100), (CLOSED, 200))

    def test_skip_boot_launch(self):
        boot = SPAWN + PREPARED + READY + CLOSED
        log = boot + SPAWN + PREPARED + READY + CLOSED
        end = len(boot) + len(SPAWN)
        times = [(end, 5), (len(log), 12)]
        self.assertEqual(startup_ns(log, times, offset=len(boot)), 7)
        for invalid in ([(end, 5), (len(log) - 1, 12)], [(end, 5), (len(log), 4)],
                        [(end, 5), (end, 6), (len(log), 12)]):
            with self.assertRaises(ValueError):
                startup_ns(log, invalid, offset=len(boot))

    def test_duplicate_markers(self):
        lines = [SPAWN + b"\n", PREPARED, READY, CLOSED]
        for i, line in enumerate(lines):
            with self.subTest(marker=line), self.assertRaises(ValueError):
                repeated = lines[:i] + [line] + lines[i:]
                measure(*[(data, 100 + n) for n, data in enumerate(repeated)])

    def test_background_helper_after_frame(self):
        self.assertEqual(measure((SPAWN, 5), (PREPARED + READY, 11), (SPAWN + CLOSED, 19)), 6)

    def test_controls(self):
        for bad in (b"AXE_UNPACKED 20 ms\n" + PREPARED, PREPARED.replace(b"orbit", b"other")):
            with self.assertRaises(ValueError):
                measure((SPAWN, 5), (bad + READY, 11), (CLOSED, 19))

    def test_wrong_exit(self):
        with self.assertRaises(ValueError):
            measure((SPAWN + b"\n", 100), (PREPARED + READY, 200), (b"AXE_WINDOW_CLOSED 1\n", 300))

    def test_incomplete_log(self):
        lines = [SPAWN + b"\n", PREPARED, READY, CLOSED]
        for i, line in enumerate(lines):
            with self.subTest(missing=line), self.assertRaises(ValueError):
                measure(*[(data, 100 + n) for n, data in enumerate(lines) if n != i])
        with self.assertRaises(ValueError):
            measure((lines[0], 100), (PREPARED + READY, 200), (CLOSED[:-1], 300))

    def test_ready_before_preparation(self):
        with self.assertRaises(ValueError):
            measure((SPAWN + b"\n", 100), (READY, 200), (PREPARED + CLOSED, 300))


if __name__ == "__main__":
    unittest.main()
