"""Host regressions for shared VM disks. Requires qemu-img and qemu-io."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from common_base import DISK, overlay


class CommonBaseTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.current = self.root / "current"
        self.disk = self.root / "test.qcow2"
        for name in ("before", "after"):
            version = self.root / name
            version.mkdir()
            image = version / DISK
            with image.open("wb") as stream:
                stream.truncate(1024 * 1024)
            image.chmod(0o444)
            (version / "manifest.json").write_text(json.dumps({"size": image.stat().st_size}))
        self.current.symlink_to("before")

    def test_isolation_and_pinning(self):
        overlay(self.current, self.disk, [])
        other = self.root / "other.qcow2"
        overlay(self.current, other, [])
        self.current.unlink()
        self.current.symlink_to("after")
        info = subprocess.check_output(["qemu-img", "info", "--output=json", self.disk])
        parent = self.root / "before" / DISK
        self.assertEqual(Path(json.loads(info)["full-backing-filename"]), parent)
        subprocess.run(["qemu-io", "-f", "qcow2", "-c", "write -P 55 0 4096", self.disk], check=True)
        subprocess.run(["qemu-img", "compare", "-f", "qcow2", "-F", "raw", other, parent], check=True)
        self.assertEqual(parent.read_bytes(), bytes(1024 * 1024))
        with self.assertRaises(FileExistsError):
            overlay(self.current, self.disk, [])

    def test_writable_or_truncated_base_rejected(self):
        parent = self.current / DISK
        parent.chmod(0o600)
        with self.assertRaises(ValueError):
            overlay(self.current, self.disk, [])
        parent.write_bytes(b"short")
        parent.chmod(0o444)
        with self.assertRaises(ValueError):
            overlay(self.current, self.disk, [])
        self.assertFalse(self.disk.exists())


if __name__ == "__main__":
    unittest.main()
