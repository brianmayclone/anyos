#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compound files of WXE on the host: round trips, an independent reader and damaged files."""
import random
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parent.parent / "libs/libwxecore/win32/storage"
COUNT = 40


class CompoundFiles(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(tempfile.mkdtemp())
        cls.addClassCleanup(shutil.rmtree, cls.work)
        cls.tool = cls.work / "storage_host"
        subprocess.run(["cc", "-g", "-O1", "-Wall", "-fsanitize=address,undefined", "-fno-sanitize-recover", "-I", SOURCE,
                        HERE / "storage_host.c", SOURCE / "storage_tree.c", SOURCE / "storage_file.c", "-o", cls.tool], check=True)
        subprocess.run([cls.tool, cls.work, str(COUNT)], check=True)
        cls.files = [cls.work / f"{i}.stg" for i in range(COUNT)]

    def test_independent_reader(self):
        try:
            import olefile
        except ImportError:
            self.skipTest("olefile is not installed")
        for path in self.files:
            with olefile.OleFileIO(path, raise_defects=olefile.DEFECT_POTENTIAL) as ole:
                for entry in ole.listdir():
                    self.assertEqual(len(ole.openstream(entry).read()), ole.get_size(entry))

    def test_damaged_files(self):
        rng = random.Random(1)
        damaged = []
        for i in range(120):
            data = bytearray(self.files[i % 10].read_bytes())
            for _ in range(rng.randrange(1, 20)):
                data[rng.randrange(len(data) if rng.random() < 0.3 else min(len(data), 2048))] = rng.choice((0, 1, 0xFE, 0xFF, rng.randrange(256)))
            if rng.random() < 0.3:
                del data[rng.randrange(len(data)):]
            damaged.append(self.work / f"damaged{i}")
            damaged[-1].write_bytes(data)
        subprocess.run([self.tool, "-r", *damaged], check=True, timeout=100)


if __name__ == "__main__":
    sys.exit(unittest.main())
