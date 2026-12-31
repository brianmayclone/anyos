"""Regression cases for the two-boot APK installation evidence."""
import unittest

from axe_download import verify


LOGIN = b"AUTH: T1 authenticated as user(uid=1000, gid=1000)\r\n"
PACKAGE = b"org.billthefarmer.editor"
WINDOW = (b"AXE_BIND " + PACKAGE + b" 72 ms\r\nAXE_WINDOW_READY 420x629\nAXE_WINDOW_CLOSED 0\r\n")
OPEN = b"AXE_LOCAL_SAME " + PACKAGE + b"\n" + WINDOW
START = b"spawn: '/Users/user/Applications/Editor.app' -> T50 (flat)\n" + WINDOW
INSTALL = b"".join(b"AXE_" + tag + b" " + PACKAGE + b"\n"
                   for tag in (b"LOCAL_CONFIRM", b"FINDER_PUBLISHED", b"LOCAL_SAVED")) + WINDOW


class Download(unittest.TestCase):
    def test_both_opens_and_launcher(self):
        verify(LOGIN + INSTALL + OPEN + START, account="user", install=True)
        verify(LOGIN + START + b"compositor: logged out\n" + LOGIN, account="user", install=False)

    def test_no_substitute_for_launcher(self):
        for suffix in (b"", OPEN, START.replace(b"/Users/user", b"/System/axe"),
                       START.replace(PACKAGE, b"other"), START[:-2], START + START):
            with self.subTest(suffix=suffix), self.assertRaises(ValueError):
                verify(LOGIN + INSTALL + OPEN + suffix, account="user", install=True)

    def test_reboot_requires_fresh_start(self):
        for log in (START + LOGIN, LOGIN + OPEN, LOGIN + START.replace(b"CLOSED 0", b"CLOSED 01"),
                    LOGIN + b"compositor: logged out\n" + START):
            with self.subTest(log=log), self.assertRaises(ValueError):
                verify(log, account="user", install=False)
