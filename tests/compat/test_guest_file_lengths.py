"""Distinguish absent, empty and damaged files during installer readback."""
import io
import struct
import unittest
from unittest.mock import patch

from guest_files import entry_types, metadata, names, read


class Disk(io.BytesIO):
    """Minimal GPT and exFAT volume with a single root entry."""

    size = 32 * 512

    def __init__(self, valid, length):
        image = bytearray(self.size)
        image[512:520] = b"EFI PART"
        struct.pack_into("<QQ", image, 1024 + 128 + 32, 8, 31)
        boot = 8 * 512
        image[boot + 3:boot + 11] = b"EXFAT   "
        image[boot + 108:boot + 110] = bytes([9, 3])
        struct.pack_into("<5I", image, boot + 80, 1, 1, 8, 2, 2)
        struct.pack_into("<I", image, boot + 512 + 8, 0xffffffff)
        root = boot + 4096
        image[root:root + 2] = bytes([0x85, 2])
        image[root + 32:root + 36] = bytes([0xc0, 3, 0, 1])
        struct.pack_into("<Q", image, root + 40, valid)
        struct.pack_into("<IQ", image, root + 52, 3 if length else 0, length)
        image[root + 64] = 0xc1
        image[root + 66] = ord("x")
        image[root + 4096:root + 4100] = b"data"
        super().__init__(image)

    def __exit__(self, *_):
        # Like Overlay, stay open across reads until guest_files.read closes us.
        pass


class GuestFileLengths(unittest.TestCase):
    def files(self, valid, length):
        with patch("guest_files.Overlay", return_value=Disk(valid, length)):
            return read(None, ["/missing", "/x"])

    def test_empty_file_remains_present(self):
        self.assertEqual(self.files(0, 0), {"/x": b""})

    def test_type_lookup_distinguishes_empty_file_and_absent_path(self):
        disk = Disk(0, 0)
        with patch("guest_files.Overlay", return_value=disk):
            self.assertEqual(entry_types(None, ["/X", "/missing"]), {"/X": "file", "/missing": None})
        self.assertTrue(disk.closed)

    def test_metadata_preserves_spelling_and_native_mode(self):
        disk = Disk(4, 4)
        with disk.getbuffer() as image:
            struct.pack_into("<HHH", image, 16 * 512 + 6, 1000, 42, 0xF11)
            image[16 * 512 + 66:16 * 512 + 68] = "Ä".encode("utf-16le")
        with patch("guest_files.Overlay", return_value=disk):
            self.assertEqual(metadata(None, ["/ä", "/missing"]),
                             {"/ä": ("Ä", 1000, 42, 0xF11), "/missing": None})
        self.assertTrue(disk.closed)

    def test_directory_lists_duplicate_names_and_skips_deleted_entries(self):
        disk = Disk(0, 0)
        with disk.getbuffer() as image:
            root = 16 * 512
            for index in (1, 2):
                start = root + 96 * index
                image[start:start + 96] = image[root:root + 96]
            image[root + 96] = 0x05
        with patch("guest_files.Overlay", return_value=disk):
            self.assertEqual(names(None, "/"), ["x", "x"])
        self.assertTrue(disk.closed)

    def test_type_lookup_rejects_partial_directory(self):
        disk = Disk(1, 4096)
        with disk.getbuffer() as image:
            image[16 * 512 + 4] = 0x10
        with patch("guest_files.Overlay", return_value=disk):
            with self.assertRaisesRegex(ValueError, "partially initialized directory"):
                entry_types(None, ["/x/child"])
        self.assertTrue(disk.closed)

    def test_zero_length_fat_directory(self):
        disk = Disk(0, 0)
        root = 16 * 512
        with disk.getbuffer() as image:
            image[root + 4] = 0x10
            image[root + 33] = 1  # FAT chain, no explicit directory length
            struct.pack_into("<I", image, root + 52, 3)
            struct.pack_into("<I", image, 9 * 512 + 12, 0xffffffff)
            child = root + 4096
            image[child:child + 96] = image[root:root + 96]
            image[child + 4] = 0
            struct.pack_into("<I", image, child + 52, 0)
            image[child + 66] = ord("y")
        listing = Disk(0, 0)
        listing.write(disk.getvalue())
        with patch("guest_files.Overlay", return_value=listing):
            self.assertEqual(names(None, "/x"), ["y"])
        nested = Disk(0, 0)
        nested.write(disk.getvalue())
        with patch("guest_files.Overlay", return_value=nested):
            self.assertEqual(metadata(None, ["/x/Y", "/x/missing"]),
                             {"/x/Y": ("y", 0, 0, 0), "/x/missing": None})
        copy = Disk(0, 0)
        copy.write(disk.getvalue())
        with patch("guest_files.Overlay", return_value=copy):
            self.assertEqual(entry_types(None, ["/x", "/x/y"]), {"/x": "directory", "/x/y": "file"})
        with patch("guest_files.Overlay", return_value=disk):
            self.assertEqual(read(None, ["/x/y", "/x/missing"]), {"/x/y": b""})

    def test_empty_contiguous_directory_is_not_an_empty_file(self):
        disk = Disk(0, 0)
        with disk.getbuffer() as image:
            image[16 * 512 + 4] = 0x10
        with patch("guest_files.Overlay", return_value=disk):
            with self.assertRaisesRegex(ValueError, "empty directory stream"):
                read(None, ["/x"])

    def test_invalid_lengths_raise(self):
        for valid, length in [(2, 1), (1, 0), (1, 8193)]:
            with self.subTest(valid=valid, length=length), self.assertRaises(ValueError):
                self.files(valid, length)

    def test_unwritten_tail_still_needs_allocated_clusters(self):
        for valid in (0, 1):
            with self.subTest(valid=valid), self.assertRaisesRegex(ValueError, "cluster chain"):
                self.files(valid, 4097)

    def test_unwritten_tail_is_zero(self):
        self.assertEqual(self.files(2, 4), {"/x": b"da\0\0"})
        self.assertEqual(self.files(0, 4), {"/x": bytes(4)})


if __name__ == "__main__":
    unittest.main()
