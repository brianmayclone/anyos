"""Host checks for reports from the receiver termination probe."""

import unittest

from ended_receiver import check_rounds


class Reports(unittest.TestCase):
    def test_partial_last_interval(self):
        log = b"ENDED 00001 try3\r\nENDED 00100 good\nENDED 00101 try4\nENDED 00101 good\nENDED 00002 redo\n"
        self.assertEqual(check_rounds(log, 101), [(1, 3), (101, 4)])

    def test_exact_interval(self):
        self.assertEqual(check_rounds(b"ENDED 00100 good\nENDED 00200 good\nENDED 00000 redo\n", 200), [])

    def test_whole_retry_line_lost(self):
        log = b"ENDED 00001 try5\nENDED 00002 try6\nENDED 00002 good\nENDED 00002 redo\n"
        self.assertEqual(check_rounds(log, 2), [(1, 5), (2, 6)])
        with self.assertRaisesRegex(SystemExit, "retry count"):
            check_rounds(log.replace(b"ENDED 00001 try5\n", b""), 2)

    def test_invalid_totals(self):
        good = b"ENDED 00001 good\n"
        total = b"ENDED 00000 redo\n"
        for log in [good, total + good, good + total * 2, good + b"ENDED 00001 redo\n",
                    b"ENDED 00001 try3\n" + good + total]:
            with self.subTest(log=log), self.assertRaises(SystemExit):
                check_rounds(log, 1)

    def test_after_final_or_damaged(self):
        for suffix in [b"ENDED 00100 try1\n", b"ENDED 0000x dead\n"]:
            with self.assertRaises(SystemExit):
                check_rounds(b"ENDED 00100 good\n" + suffix + b"ENDED 00001 redo\n", 100)

    def test_missing_or_invalid_reports(self):
        for prefix in [b"", b"ENDED 00100 dead\n", b"ENDED 00100 fork\n",
                       b"ENDED 00100 good\nENDED 00100 good\n",
                       b"ENDED 00100 good\nENDED 00001 try3\n",
                       b"ENDED 00100 good\nENDED 00101 try0\n",
                       b"ENDED 00100 good\nENDED 00101 try1\nENDED 00101 try2\n",
                       b"ENDED 00100 good\nENDED 00102 try1\n"]:
            with self.subTest(prefix=prefix), self.assertRaises(SystemExit):
                check_rounds(prefix + b"ENDED 00101 good\nENDED 00000 redo\n", 101)


if __name__ == "__main__":
    unittest.main()
