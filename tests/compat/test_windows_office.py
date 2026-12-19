"""Offline diagnostic output checks. No vendor binaries needed."""
import contextlib
import io
import unittest
from unittest.mock import Mock

from windows_office import RETAIL_LAUNCH, diagnose, installer_timeout, process_result


class InstallerResult(unittest.TestCase):
    def test_cpp_failure_stage_and_type(self):
        prefix = b"WXE64: unhandled exception 0xe06d7363 C++ stage terminate C++ type "
        result, ok = process_result(prefix + b".?AVOException@@\r\n", True)
        self.assertFalse(ok)
        self.assertIn("C++ stage terminate  type .?AVOException@@", result)
        for malformed in (b"folder/file", b"A" * 101, b"Type extra"):
            result, ok = process_result(prefix + malformed + b"\n", True)
            self.assertFalse(ok)
            self.assertNotIn("C++ stage", result)

    def test_deployment_budget(self):
        target = "setup.exe /configure odt.xml"
        self.assertEqual(installer_timeout(target, True, None), 1800)
        self.assertEqual(installer_timeout(target, False, None), 60)
        self.assertEqual(installer_timeout("odt.exe", True, None), 60)
        self.assertEqual(installer_timeout(target, True, 900), 900)

    def test_detached_workers_share_deadline(self):
        guest = Mock(offset=0, done=b"code=0 ")
        for code in (0, 7):
            guest.wait.reset_mock()
            guest.wait.side_effect = [
                b"wxe spawn: '/Office/OfficeClickToRun.exe' -> T63 (pe32+, 20 pages)\n"
                b"wxe run: process 42 exited with 0\n",
                b"wxe spawn: '/Office/OfficeClickToRun.exe' -> T79 (pe32+, 20 pages)\n"
                b"lxe exit: tid=63 parent=42 code=0 ",
                f"lxe exit: tid=79 parent=63 code={code} ".encode()]
            with unittest.mock.patch("windows_office.time.monotonic", side_effect=[10, 15, 21]), \
                    unittest.mock.patch("windows_office.time.sleep"), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(diagnose(guest, "setup.exe /configure odt.xml", 90), code == 0)
            self.assertEqual([call.args[1] for call in guest.wait.call_args_list], [90, 85, 79])

    def test_custom_timeout_keeps_setup_pending(self):
        result, ok = process_result(b"", True, 620)
        self.assertFalse(ok)
        self.assertIn("timeout after 620s", result)

    def test_win64_delay_import_is_bound_to_its_own_exception(self):
        prefix = (b"WXE32: unresolved EarlierLookup\n"
                  b"WXE64: unhandled exception 0xc06d007f delay import ")
        for name in (b"test.dll!Func", b"test.dll!#123", b"test.dll"):
            result, ok = process_result(prefix + name + b"\r\n", True)
            self.assertFalse(ok)
            self.assertIn("PE32+ unhandled 0xc06d007f  delay import " + name.decode(), result)
            self.assertNotIn("EarlierLookup", result)
        result, ok = process_result(prefix + b"folder/test.dll!Func\n", True)
        self.assertFalse(ok)
        self.assertNotIn("folder", result)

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

    def test_click_to_run_outcome_is_independent_of_setup(self):
        started = (b"wxe spawn: '/Office/OfficeClickToRun.exe' -> T63 (pe32+, 20 pages)\n"
                   b"lxe exit: tid=630 parent=42 code=0 waiter=0\n")
        launcher = b"wxe run: process 42 exited with 0\n"
        pending, ok = process_result(started + launcher, False)
        self.assertFalse(ok)
        self.assertIn("result pending", pending)
        failure = (b"WXE64: unhandled exception 0xe06d7363\n"
                   b"lxe exit: tid=63 parent=42 code=3765269347 waiter=0\n")
        result, ok = process_result(started + failure + launcher, False)
        self.assertFalse(ok)
        self.assertIn("PE32+ unhandled 0xe06d7363", result)
        self.assertIn("OfficeClickToRun.exe exit 0xe06d7363", result)
        self.assertFalse(process_result(failure + launcher, False)[1])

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

    def test_independent_worker_failures(self):
        result, ok = process_result(
            b"WXE32: unresolved RegisterRawInputDevices\nWXE32: unhandled exception 0xC06D007F\n"
            b"WXE32: unresolved DrawTextW\nWXE32: unhandled exception 0xC06D007F\n"
            b"WXE32: unresolved ignored.dll\nwxe run: process 1 exited with 0\n", False)
        self.assertFalse(ok)
        self.assertLess(result.index("RegisterRawInputDevices"), result.index("DrawTextW"))
        self.assertNotIn("ignored", result)

    def test_child_crash_before_normal_exit_notice(self):
        launch = b"wxe spawn: '/OfficeClickToRun.exe' -> T91 (pe32+, 27 pages)\n"
        for tid, crashed in [(b"91", True), (b"910", False)]:
            result, ok = process_result(
                launch + b"WXE32: unresolved optional.dll\n[42] --- Thread Crash Report ---\r\n"
                b"[43]   TID:    " + tid + b"\n", True)
            self.assertFalse(ok)
            self.assertEqual("main thread crashed" in result, crashed)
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
