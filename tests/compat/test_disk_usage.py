import os
from pathlib import Path
import tempfile
import unittest

from disk_usage import inventory


class DiskUsageTest(unittest.TestCase):
    def test_sparse_disk_aliases_and_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for suite in ("first", "other"):
                (root / suite).mkdir()
            disk = root / "first/run.qcow2"
            with disk.open("wb") as stream:
                stream.write(b"test")
                stream.truncate(16 << 30)
            os.link(disk, root / "other/link.img")
            (root / "alias").symlink_to(root / "first")
            (root / "alias.raw").symlink_to(disk)
            (root / "other/test.log").write_text("kept")
            self.assertEqual(inventory(root), ({"first": (1, disk.stat().st_blocks * 512)}, []))
            self.assertEqual(disk.stat().st_size, 16 << 30)
