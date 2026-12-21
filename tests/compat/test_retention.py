import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from disk_usage import SUFFIXES
from retention import audit, record, session


class RetentionTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.base = self.root / "base.img"
        with self.base.open("wb") as stream:
            stream.truncate(1 << 20)
        self.disk = self.create("guest.img", self.base)
        record(self.disk, self.base, disposable=True)

    def create(self, name, parent):
        disk = self.root / name
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F",
                        "raw" if parent == self.base else "qcow2", "-b", parent, disk], check=True)
        return disk

    def check_empty(self):
        self.assertEqual(audit(self.root, 0, SUFFIXES), ({}, []))

    def test_multiple_runs_and_nested_unclassified_backing(self):
        for _ in range(3):
            with session(self.disk, False):
                self.check_empty()
            self.assertEqual(audit(self.root, 0, SUFFIXES),
                             ({self.disk: self.disk.stat().st_blocks * 512}, []))
        self.assertEqual(audit(self.root, 48 * 3600, SUFFIXES), ({}, []))
        child = self.create("child.qcow2", self.disk)
        self.create("grandchild.qcow2", child)
        self.check_empty()

    def test_retained_or_failed(self):
        with self.assertRaises(RuntimeError):
            with session(self.disk, False):
                raise RuntimeError("guest failed")
        self.check_empty()
        with session(self.disk, False):
            pass
        self.check_empty()
        for persistent in (False, True):
            disk = self.create(str(persistent) + ".qcow2", self.base)
            record(disk, self.base, disposable=persistent)
            with session(disk, persistent):
                pass
            self.check_empty()

    def test_competing_run_and_keep(self):
        with session(self.disk, False):
            with self.assertRaises(BlockingIOError):
                with session(self.disk, False):
                    self.fail("overlapping lease")
            self.check_empty()
        (self.root / "guest.img.keep").touch()
        self.check_empty()

    def test_hardlink_or_replaced_disk_invalidates_report(self):
        with session(self.disk, False):
            pass
        other = self.root / "alias.img"
        os.link(self.disk, other)
        self.assertTrue(audit(self.root, 0, SUFFIXES)[1])
        self.disk.unlink()
        self.create("guest.img", self.base)
        self.assertTrue(audit(self.root, 0, SUFFIXES)[1])

    def test_broken_chain_suppresses_all_candidates(self):
        with session(self.disk, False):
            pass
        self.create("lost.qcow2", self.disk)
        self.disk.rename(self.root / "moved.img")
        candidates, errors = audit(self.root, 0, SUFFIXES)
        self.assertFalse(candidates)
        self.assertTrue(errors)
