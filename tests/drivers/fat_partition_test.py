# SPDX-License-Identifier: MIT
"""Host checks for the partitioned FAT16 fixture."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from fat_files import add, files
from fat_partition import Partition, mounted_partition


class PartitionTest(unittest.TestCase):
    def test_partition_and_copy(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            volume = folder / "fat.img"
            with volume.open("xb") as stream:
                stream.truncate(64 << 20)
            subprocess.run(["mkfs.fat", "-F", "16", "-h", "2048", volume], check=True)
            add(volume, "TEST.BIN", b"before")
            part = Partition(volume)
            table = json.loads(subprocess.check_output(
                ["sfdisk", "--json", part.image]))["partitiontable"]
            self.assertEqual(table["label"], "dos")
            entry, = table["partitions"]
            self.assertEqual((entry["start"], entry["size"], int(entry["type"], 16)),
                             (2048, 131072, 6))
            self.assertEqual(files(part.extract(folder / "before.img")), {"TEST.BIN": b"before"})
            # Simulate changed guest data at the extent independently read by sfdisk.
            add(volume, "COPY.BIN", b"after")
            with part.image.open("r+b") as disk:
                disk.seek(entry["start"] * 512)
                disk.write(volume.read_bytes())
            result = part.extract(folder / "after.img")
            self.assertEqual(files(result), {"TEST.BIN": b"before", "COPY.BIN": b"after"})
            subprocess.run(["fsck.fat", "-n", result], check=True)
            for offset in (450, 2048 * 512 - 1, (2048 + 131072) * 512):
                with self.subTest(offset=offset), part.image.open("r+b", buffering=0) as disk:
                    disk.seek(offset)
                    original = disk.read(1)
                    disk.seek(offset)
                    disk.write(bytes([original[0] ^ 1]))
                    with self.assertRaises(ValueError):
                        part.extract(folder / "bad.img")
                    disk.seek(offset)
                    disk.write(original)

    def test_ordered_mount(self):
        start = b"[123] vfs: /Volumes/disk12p1 has Fat16\r\n"
        mount = b"[124]   [auto-mount] sdm1 -> /Volumes/disk12p1 (4)\r\n"
        self.assertEqual(mounted_partition(start + mount), "/Volumes/disk12p1")
        for bad in (start, mount + start, start + mount * 2, start * 2 + mount,
                    start + mount.replace(b"12p1", b"12p10"),
                    start + mount.replace(b"sdm1", b"sdn1"),
                    (start + mount).replace(b"12p1", b"0p1").replace(b"sdm1", b"sda1"),
                    (start + mount).replace(b"12p1", b"12"),
                    start.replace(b"Fat16", b"Fat32") + mount):
            with self.subTest(log=bad), self.assertRaises(ValueError):
                mounted_partition(bad)


if __name__ == "__main__":
    unittest.main()
