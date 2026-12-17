"""Offline diagnostic output checks. No vendor binaries needed."""
import unittest

from windows_office import process_result


class InstallerResult(unittest.TestCase):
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
