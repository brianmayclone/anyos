"""Negative controls for file transfer evidence from stopped guests."""
from unittest import TestCase
from unittest.mock import patch

from selfhost.extract import EntryMetadata
from verify_file_drop import verify


class FileDrop(TestCase):
    def setUp(self):
        self.files = {"A Bär.txt": b"first", "B.txt": b"second"}
        self.selected = ["A Bär.txt"]
        self.target = "/out/A Bär.txt"
        self.data = {f"/in/{name}": data for name, data in self.files.items()}
        self.data[self.target] = b"first"
        self.info = {path: EntryMetadata(path.split("/")[-1], 1000, 10, 0xf11)
                     for path in self.data}

    def check(self, names):
        with patch("guest_files.names", side_effect=[list(self.files), names]), \
             patch("guest_files.metadata", return_value=self.info), \
             patch("guest_files.read", return_value=self.data), patch("builtins.print"):
            verify(None, self.files, "/in", "/out", self.selected)

    def test_same_directory_is_not_a_copy(self):
        for target in ("/in", "/IN", "/in/", "In"):
            with self.subTest(target=target), self.assertRaisesRegex(ValueError, "different directories"):
                verify(None, self.files, "/in", target, list(self.files))

    def test_exact_copy(self):
        self.check(self.selected)

    def test_cancellation_requires_existing_empty_folder(self):
        self.selected = []
        self.check([])
        for names in (None, ["B.txt"]):
            with self.assertRaises(ValueError):
                self.check(names)

    def test_duplicate_unselected_or_renamed(self):
        for names in (self.selected * 2, list(self.files), ["a bär.txt"], ["A Bär 2.txt"]):
            with self.subTest(names=names), self.assertRaises(ValueError):
                self.check(names)

    def test_changed_bytes(self):
        self.data[self.target] = b"other"
        with self.assertRaisesRegex(ValueError, "bytes"):
            self.check(self.selected)

    def test_implicit_full_access(self):
        self.info[self.target] = self.info[self.target]._replace(mode=0)
        with self.assertRaisesRegex(ValueError, "mode changed"):
            self.check(self.selected)
