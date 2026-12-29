# SPDX-License-Identifier: MIT
"""Exercise the ClassicWorld comparison with tiny gzip NBT fixtures."""
from contextlib import redirect_stderr, redirect_stdout
import gzip
import io
from pathlib import Path
import struct
import tempfile
import unittest

from windows_classicworld import main


def tag(kind, name, payload):
    return struct.pack(">BH", kind, len(name)) + name + payload


def array(name, data):
    return tag(7, name, struct.pack(">i", len(data)) + data)


BLOCKS = bytes(range(24))


def world(dims=(2, 3, 4), blocks=BLOCKS, uuid=bytes(16), extra=b""):
    sizes = b"".join(tag(2, name, struct.pack(">h", size))
                     for name, size in zip((b"X", b"Y", b"Z"), dims))
    fields = tag(1, b"FormatVersion", b"\x01") + array(b"UUID", uuid) + sizes
    return tag(10, b"ClassicWorld", fields + array(b"BlockArray", blocks) + extra + b"\0")


class CompareWorlds(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.left = Path(temp.name) / "first.cw"
        self.right = Path(temp.name) / "second.cw"
        self.left.write_bytes(gzip.compress(world(), mtime=1))

    def compare(self, expected, data=None):
        if data is not None:
            self.right.write_bytes(gzip.compress(data, mtime=2))
        with redirect_stdout(io.StringIO()) as output, redirect_stderr(io.StringIO()):
            status = main([str(self.left), str(self.right)])
        self.assertEqual(status, expected)
        return output.getvalue()

    def test_fluid_contact_in_original_world(self):
        # Index 9 is x=1, y=1, z=0. Each layer has eight blocks.
        for neighbor, contact in [(8, True), (11, True), (17, True),
                                  (1, False), (10, False), (7, False)]:
            with self.subTest(neighbor=neighbor):
                blocks = bytearray(24)
                blocks[9], blocks[neighbor] = 9, 11
                self.left.write_bytes(gzip.compress(world(blocks=bytes(blocks))))
                blocks[9] = blocks[neighbor] = 1
                output = self.compare(1, world(blocks=bytes(blocks)))
                self.assertIn("2 of 24 blocks changed", output)
                self.assertIn(f"9 -> 1, opposite fluid beside or above in original={contact}, count=1", output)

    def test_equal_fields_with_different_gzip_headers(self):
        self.compare(0, world())

    def test_opposite_corners_and_uuid(self):
        self.compare(1, world(blocks=b"\xff" + BLOCKS[1:-1] + b"\x00"))
        self.compare(1, world(uuid=bytes(15) + b"\x01"))

    def test_dimensions_and_volume(self):
        for dims in ((4, 3, 2), (0, 3, 4), (2, -3, 4), (2, 3)):
            with self.subTest(dims=dims):
                self.compare(2, world(dims=dims))
        for blocks in (BLOCKS[:-1], BLOCKS + b"\0"):
            self.compare(2, world(blocks=blocks))

    def test_unsupported_or_corrupt_nbt(self):
        for data in (world(extra=array(b"BlockArray2", bytes(24))),
                     world().replace(b"ClassicWorld", b"AnotherWorld"),
                     world().replace(array(b"BlockArray", BLOCKS), b""),
                     world()[:-2], world()[:-1]):
            with self.subTest(data=data):
                self.compare(2, data)

    def test_missing_or_damaged_file(self):
        self.compare(2)
        self.right.write_bytes(gzip.compress(world())[:-4])
        self.compare(2)


if __name__ == "__main__":
    unittest.main()
