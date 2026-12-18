"""Offline diagnostic output checks. No vendor binaries needed."""
import contextlib
import io
import unittest
from unittest.mock import Mock

from windows_office import RETAIL_LAUNCH, diagnose, process_result


class InstallerResult(unittest.TestCase):
    def test_detached_retail_child(self):
        guest = Mock(offset=0, done=b"code=0 ")
        first = (b"wxe spawn: '/Users/Default/Office/Setup64.exe' -> T127 (pe32)\n"
                 b"wxe run: process 99 exited with 0\n"
                 b"lxe exit: tid=1270 parent=0 code=0 waiter=0\n")
        for code in (0, 3):
            guest.wait.side_effect = [first, f"lxe exit: tid=127 parent=0 code={code} waiter=0\n".encode()]
            with contextlib.redirect_stdout(io.StringIO()) as log:
                self.assertEqual(diagnose(guest, RETAIL_LAUNCH), code == 0)
            self.assertIn(f"Setup64.exe exit {code}", log.getvalue())
        guest.wait.side_effect = [b"wxe run: process 99 exited with 0\n"]
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertFalse(diagnose(guest, RETAIL_LAUNCH))

    def test_worker_exception_precedes_other_lookups(self):
        result, ok = process_result(
            b"WXE32: unresolved IsDialogMessageW\n"
            b"WXE32: unhandled exception 0xC06D007F\n"
            b"WXE32: unresolved module unrelated.dll\n"
            b"wxe run: process 2 exited with 0\n", False)
        self.assertFalse(ok)
        self.assertIn("0xC06D007F", result)
        self.assertIn("IsDialogMessageW", result)
        self.assertNotIn("unrelated", result)

    def test_aborted_worker_fails_even_with_clean_launcher_exit(self):
        result, ok = process_result(
            b"WXE32: abort\r\nWXE32: unresolved module optional.dll\n"
            b"wxe run: process 2 exited with 0\n", False)
        self.assertFalse(ok)
        self.assertIn("CRT abort", result)
        self.assertNotIn("optional", result)

    def test_optional_probes_allow_success(self):
        self.assertEqual(process_result(b"WXE32: unresolved module optional.dll\n"
                                        b"wxe run: process 2 exited with 0\n", False),
                         ("Windows exit 0", True))

    def test_incomplete_execution(self):
        self.assertIsNone(process_result(b"launch failed", False))
        self.assertFalse(process_result(b"", True)[1])
        for failure in [b"WXE32: missing USER32!Function", b"--- Thread Crash Report ---"]:
            self.assertFalse(process_result(failure + b"\nwxe run: process 2 exited with 0", False)[1])


if __name__ == "__main__":
    unittest.main()
