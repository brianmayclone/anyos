# SPDX-License-Identifier: MIT
"""Ensure that both editors persist the complete selection to a different file."""
from unittest import TestCase
from unittest.mock import patch

from windows_npp_clipboard import FOX, KIWI, NATIVE, WINDOWS, verify


class SavedSelections(TestCase):
    @patch("windows_npp_clipboard.read")
    def test_round_trip(self, read):
        saved = {NATIVE: FOX + b"\n" + KIWI, WINDOWS: KIWI + b"\r\n" + FOX}
        read.return_value = saved
        verify(None)
        for path, data in saved.items():
            for damaged in (data[:-4], data.splitlines()[0], data.decode().encode("ascii", "replace")):
                with self.subTest(path=path, damaged=damaged), self.assertRaises(RuntimeError):
                    read.return_value = {**saved, path: damaged}
                    verify(None)
