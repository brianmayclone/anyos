"""Offline fixtures. Run python3 tests/axe/arm64/test_package_pins.py."""
import hashlib
import io
from pathlib import Path
import struct
import tempfile
import unittest
import warnings
import zipfile

import package_pins as pins


LIB = "lib/arm64-v8a/libsample.so"


def elf():
    data = bytearray(0x1200)
    data[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<HHIQQ", data, 16, 3, 183, 1, 0, 64)
    struct.pack_into("<HHH", data, 52, 64, 56, 2)
    struct.pack_into("<IIQQQQQQ", data, 64, 1, 4, 0, 0, 0, 512, 512, 4096)
    struct.pack_into("<IIQQQQQQ", data, 120, 1, 5, 0x1040, 0x2040, 0, 128, 128, 4096)
    return data


def apk(*members, aligned=True):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as archive:
        for name, data, method in members:
            info = zipfile.ZipInfo(name)
            if aligned:
                padding = -(out.tell() + 30 + len(name) + 4) % 4096
                info.extra = struct.pack("<HH", 0xcafe, padding) + bytes(padding)
            archive.writestr(info, data, compress_type=method)
    return out.getvalue()


class PackagePins(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_exact_spec_and_partial_last_chunk(self):
        data = bytes(elf()).ljust(1 << 20, b"-") + b"tail"
        path = self.root / "sample.so"
        path.write_bytes(data)
        first = hashlib.sha256(data[:-4]).hexdigest()
        last = hashlib.sha256(b"tail").hexdigest()
        self.assertEqual(pins.fields(path, hashlib.sha256(data).hexdigest()),
                         f'size: 1048580,\npins: "{first}\\n{last}",\ncode: &[(4096, 0xc0)],')
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            pins.fields(path, first)

    def test_apk_offsets_and_chunk_include_whole_zip(self):
        data = apk((LIB, elf(), 0), (LIB.replace("sample", "extra"), elf(), 0))
        path = self.root / "sample.apk"
        path.write_bytes(data)
        digest = hashlib.sha256(data).hexdigest()
        self.assertEqual(pins.fields(path, digest),
                         f'size: {len(data)},\npins: "{digest}",\n'
                         'code: &[(8192, 0xc0), (16384, 0xc0)],')

    def test_no_direct_mapping_for_other_abis_assets_or_deflate(self):
        data = apk(("lib/x86_64/libsample.so", b"x86", 0),
                   ("assets/libsample.so", elf(), 0), (LIB, elf(), 8))
        self.assertEqual(pins.apk_code(data), [])

    def test_invalid_elf_layouts(self):
        for offset, fmt, value in [
            (4, "B", 1), (5, "B", 2), (16, "H", 2), (18, "H", 62),
            (32, "Q", 0xffff), (54, "H", 32), (56, "H", 82),
            (64, "I", 3), (124, "I", 7), (124, "I", 4), (128, "Q", 0x3040),
            (136, "Q", 0x2001), (136, "Q", 0x40), (160, "Q", 129),
            (168, "Q", 512), (168, "Q", 4097),
        ]:
            with self.subTest(offset=offset, value=value), self.assertRaises(ValueError):
                data = elf()
                struct.pack_into("<" + fmt, data, offset, value)
                pins.elf_code(data)

    def test_rejects_bad_member_paths_alignment_and_duplicates(self):
        member = (LIB, elf(), 0)
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            duplicate = apk(member, member)
        for data in [duplicate, apk(member, aligned=False),
                     apk((LIB.replace("libsample", "../libother"), elf(), 0)),
                     apk((LIB, b"bad", 0))]:
            with self.assertRaises(ValueError):
                pins.apk_code(data)

    def test_local_header_must_match_directory_and_payload(self):
        for offset in [6, 8, 14, 18, 22, 30, 4096 + 512]:
            with self.subTest(offset=offset), self.assertRaises((ValueError, zipfile.BadZipFile)):
                data = bytearray(apk((LIB, elf(), 0)))
                data[offset] ^= 1
                pins.apk_code(data)


if __name__ == "__main__":
    unittest.main()
