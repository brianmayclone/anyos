# SPDX-License-Identifier: MIT
"""Check the batch process tree without booting a guest."""
import unittest

from windows_batch import verify


def spawn(bits, tid):
    folder, image = ("System32", "pe32+") if bits == 64 else ("SysWOW64", "pe32")
    path = f"Windows/{folder}/cmd.exe"
    if tid == 100:
        path = path.lower()
    return f"[10] wxe spawn: '/System/var/wxe/drive_c/{path}' -> T{tid} ({image}, 3501 pages)"


def batch(bits):
    rows = [spawn(bits, 100)]
    for tid, code in enumerate((3010, 7, 7, 0, 9), 101):
        rows.append(spawn(32 if tid == 103 else bits, tid))
        # A helper can exit with the same code before the actual child.
        rows.append(f"[20] lxe exit: tid={tid + 200} parent=0 code={code} waiter=0 children_killed=0")
        rows.append(f"[20] lxe exit: tid={tid} parent=100 code={code} waiter=0 children_killed=0")
    rows.extend(["caret & sign (ok) 100%", "wxe run: process 100 exited with 42",
                 "[2030] lxe exit: tid=100 parent=90 code=42 waiter=90 children_killed=0"])
    return ("\r\n".join(rows) + "\r\n").encode()


class WindowsBatch(unittest.TestCase):
    def test_both_command_processors(self):
        for bits in (32, 64):
            with self.subTest(bits=bits):
                verify(bits, batch(bits))

    def test_wrong_image_or_missing_child(self):
        data = batch(64)
        for old, new in [
            (b"windows/system32/", b"windows/syswow64/"),
            (spawn(32, 103).encode(), spawn(64, 103).encode()),
            (b"T100 (pe32+,", b"T100 (pe32,"),
            (b"cmd.exe' -> T103", b"other.exe' -> T103"),
            (b"tid=101 parent=100", b"tid=101 parent=110"),
            (b"tid=102 parent=100", b"tid=202 parent=100"),
            (b"parent=100 code=3010", b"parent=100 code=301"),
            (b"process 100 exited", b"process 101 exited"),
            (b"caret & sign (ok) 100%", b""),
            (b"exited with 42", b"exited with 420"),
        ]:
            with self.subTest(old=old):
                self.assertIn(old, data)
                with self.assertRaises(RuntimeError):
                    verify(64, data.replace(old, new, 1))

    def test_diagnostics_and_repeated_runs(self):
        data = batch(32)
        for invalid in (b"BAD quiet-file [] 1\r\n" + data, data + data):
            with self.assertRaises(RuntimeError):
                verify(32, invalid)


if __name__ == "__main__":
    unittest.main()
