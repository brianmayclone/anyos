# SPDX-License-Identifier: MIT
"""Verify that WXE service summaries retain only complete public fields."""
import unittest

from windows_services import extract


class ServiceTrace(unittest.TestCase):
    def test_order_and_redaction(self):
        lines = [
            b"[42] wxe svc 0x02b9 rip=0xf00 a1=0x1 a2=0x2 a3=0x3 a4=0x4\r\n",
            b"wxe refused: P13 service 0x02b9 error 38 a1=0x1 a2=0x2\n",
            b"[55] wxe run: process 13 exited with 0\n",
            b"[56] wxe exception: T14 0xc0000005 in C:\\private\\test.exe at 0x1234\r\n",
        ]
        self.assertEqual(list(extract(iter(lines))), [
            "line=1 tick=42 wxe svc 0x02b9",
            "line=2 tick=- wxe refused: P13 service 0x02b9 error 38",
            "line=3 tick=55 wxe run: process 13 exited with 0",
            "line=4 tick=56 wxe exception: T14 0xc0000005",
        ])

    def test_only_at_start_and_preserve_line_numbers(self):
        lines = [
            b"user text: wxe svc 0x02b9 rip=0x1234\n",
            b"[42] echo wxe run: process 13 exited with 0\n",
            b"[42]wxe run: process 13 exited with 0\n",
            b"wxe run: process 13 exited with 3221225477\r\n",
            b"[55] wxe run: process 13 exited with 0",
        ]
        self.assertEqual(list(extract(lines)), [
            "line=4 tick=- wxe run: process 13 exited with 3221225477",
        ])

    def test_incomplete_or_malformed_fields(self):
        for line in (b"wxe sv 0x02b9", b"wxe svc 0x02b", b"wxe svc 0x02b9z",
                     b"wxe refused: P service 0x02b9 error 38",
                     b"wxe refused: P13 service 0x02b9 error ",
                     b"wxe refused: P13 service 0x02b9 error 38x",
                     b"wxe run: process 13 exited with 0x",
                     b"wxe exception: T14 0xc000000",
                     b"wxe exception: T14 0xc0000005g"):
            with self.subTest(line=line):
                self.assertEqual(list(extract([line + b"\n"])), [])


if __name__ == "__main__":
    unittest.main()
