# SPDX-License-Identifier: MIT
"""Check that release probes use the intended clean publication."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from windows_setup_exit import clean_base


class ReleaseBase(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.commit = "1234567890" * 4
        self.publish("clean")

    def publish(self, flavor):
        (self.root / "manifest.json").write_text(json.dumps(dict(commit=self.commit, flavor=flavor)))

    def test_pins_resolved_path(self):
        link = self.root / "current"
        link.symlink_to(self.root)
        for expected in (None, self.commit, self.commit[:10]):
            self.assertEqual(clean_base(link, expected), self.root.resolve())

    def test_rejects_wrong_or_ambiguous_revision(self):
        for expected in ("", "123", "abcde12345", self.commit + "0", "123456789g"):
            with self.subTest(expected=expected), self.assertRaises(RuntimeError):
                clean_base(self.root, expected)

    def test_requires_clean_even_without_pin(self):
        self.publish("lxe")
        with self.assertRaises(RuntimeError):
            clean_base(self.root, None)
