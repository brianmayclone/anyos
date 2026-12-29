"""Reading an overlay gives the same bytes as qemu-img."""
import io
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from guest_files import Overlay

CLUSTER = 65536


class OverlayOpenTest(unittest.TestCase):
    def test_closes_partial_open(self):
        header = struct.pack(">4sIQIIQIIQ", b"QFI\xfb", 2, 48, 4, 16, CLUSTER, 0, 1, 52) + b"base"
        for contents, failure in [
            ([bytes(48)], ValueError),
            ([header, FileNotFoundError()], FileNotFoundError),
            ([header, b"QFI\xfb"], ValueError),
            ([header, b"raw"], struct.error),  # truncated first-level table
        ]:
            with self.subTest(failure=failure, files=len(contents)):
                opened = [io.BytesIO(b) if isinstance(b, bytes) else b for b in contents]
                with patch("guest_files.open", side_effect=opened):
                    with self.assertRaises(failure):
                        Overlay("disk")
                for stream in opened:
                    if isinstance(stream, io.BytesIO):
                        self.assertTrue(stream.closed)


@unittest.skipUnless(shutil.which("qemu-img") and shutil.which("qemu-io"), "needs QEMU")
class OverlayTest(unittest.TestCase):
    def test_same_as_qemu(self):
        with tempfile.TemporaryDirectory() as folder:
            base, disk, flat = (Path(folder) / name for name in ("base.raw", "test.qcow2", "flat.raw"))
            base.write_bytes(os.urandom(5 * CLUSTER + 512))
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", base, disk], check=True)
            subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 7 70000 3000", "-c", f"write -z {2 * CLUSTER} {CLUSTER}", disk],
                           check=True, stdout=subprocess.DEVNULL)
            subprocess.run(["qemu-img", "convert", "-O", "raw", disk, flat], check=True)
            wanted = flat.read_bytes()
            overlay = Overlay(disk)
            self.addCleanup(overlay.close)
            self.assertEqual(overlay.size, len(wanted))
            for start, size in ((0, len(wanted)), (69990, 3100), (2 * CLUSTER - 5, CLUSTER + 10), (len(wanted) - 3, 100)):
                overlay.seek(start)
                self.assertEqual(overlay.read(size), wanted[start:start + size])

    def test_refuses_other_files(self):
        with tempfile.TemporaryDirectory() as folder:
            raw = Path(folder) / "raw"
            raw.write_bytes(bytes(4096))
            with self.assertRaises(ValueError):
                Overlay(raw)


if __name__ == "__main__":
    unittest.main()
