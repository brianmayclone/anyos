"""Host regressions for shared VM disks. Requires qemu-img and qemu-io."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from common_base import DISK, check_baseline, overlay, share_models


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

    def test_reject_stale_nested_overlay_at_boot(self):
        versions = self.root / "versions"
        versions.mkdir()
        base = (self.root / "before").rename(versions / "before")
        (base / "manifest.json").write_text(json.dumps(
            dict(size=(base / DISK).stat().st_size, flavor="lxe", commit="before")))
        self.current.unlink()
        self.current.symlink_to(base)
        overlay(self.current, self.disk, [])
        child = self.root / "child.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2",
                        "-b", self.disk, child], check=True)
        check_baseline(child, "qcow2", self.root)
        self.current.unlink()
        self.current.symlink_to("after")
        for disk, fmt in [(child, "qcow2"), (base / DISK, "raw")]:
            with self.assertRaisesRegex(ValueError, "Stale VM base"):
                check_baseline(disk, fmt, self.root)

    def test_share_only_equal_read_only_models(self):
        path = Path("sysroot/System/Library/Models")
        old, new = self.root / "before" / path, self.root / "after" / path
        for directory in (old, new):
            directory.mkdir(parents=True)
            for name in ("equal", "changed", "writable"):
                f = directory / (name + ".gguf")
                f.write_bytes(b"abcd")
                f.chmod(0o600)
        (old / "equal.gguf").chmod(0o400)
        (old / "changed.gguf").chmod(0o400)
        (new / "changed.gguf").write_bytes(b"efgh")
        (old / "redirect.gguf").symlink_to("equal.gguf")
        (new / "redirect.gguf").write_bytes(b"abcd")
        share_models(self.root / "before", self.root / "after")
        self.assertTrue((old / "equal.gguf").samefile(new / "equal.gguf"))
        for name in ("changed", "writable", "redirect"):
            self.assertFalse((old / (name + ".gguf")).samefile(new / (name + ".gguf")))
        self.assertEqual((new / "changed.gguf").read_bytes(), b"efgh")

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
