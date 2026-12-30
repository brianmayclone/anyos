"""Host checks for reports from the receiver termination probe."""

import unittest

from ended_receiver import check_rounds


class Reports(unittest.TestCase):
    def test_partial_last_interval(self):
        log = b"ENDED 00001 try3\r\nENDED 00100 good\nENDED 00101 try4\nENDED 00101 good\n"
        self.assertEqual(check_rounds(log, 101), [(1, 3), (101, 4)])

    def test_exact_interval(self):
        self.assertEqual(check_rounds(b"ENDED 00100 good\nENDED 00200 good\n", 200), [])

    def test_after_final_or_damaged(self):
        for suffix in [b"ENDED 00100 try1\n", b"ENDED 0000x dead\n"]:
            with self.assertRaises(SystemExit):
                check_rounds(b"ENDED 00100 good\n" + suffix, 100)

    def test_missing_or_invalid_reports(self):
        for prefix in [b"", b"ENDED 00100 dead\n", b"ENDED 00100 fork\n",
                       b"ENDED 00100 good\nENDED 00100 good\n",
                       b"ENDED 00100 good\nENDED 00001 try3\n",
                       b"ENDED 00100 good\nENDED 00101 try0\n",
                       b"ENDED 00100 good\nENDED 00101 try1\nENDED 00101 try2\n",
                       b"ENDED 00100 good\nENDED 00102 try1\n"]:
            with self.subTest(prefix=prefix), self.assertRaises(SystemExit):
                check_rounds(prefix + b"ENDED 00101 good\n", 101)


if __name__ == "__main__":
    unittest.main()
