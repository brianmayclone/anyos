"""Small synthetic exFAT partition and dm-log-writes records for version_cuts."""
from pathlib import Path
import struct
import tempfile
import unittest

from version_cuts import replay, FLUSH

START = 4096
OLD = b"A" * 1024
NEW = b"B" * 1024
TARGET = "/Users/cut/a"


def entry(name, first, folder=False):
    item = bytearray(96)
    item[:2] = bytes([0x85, 2])
    item[4] = 16 if folder else 32
    item[32:36] = bytes([0xc0, 3, 0, len(name)])
    size = 512 if folder else 1024
    struct.pack_into("<QIIQ", item, 40, size, 0, first, size)
    item[64] = 0xc1
    item[66:66+len(name)*2] = name.encode("utf-16le")
    total = 0
    for b in item[:2] + item[4:]:
        total = ((total >> 1 | total << 15) + b) & 0xffff
    struct.pack_into("<H", item, 2, total)
    return bytes(item)


def fixture():
    # Heap starts at sector 2, so cluster numbers equal sectors.
    disk = bytearray(18 * 512)
    disk[3:11] = b"EXFAT   "
    struct.pack_into("<5I", disk, 80, 1, 1, 2, 16, 3)
    disk[108] = 9
    disk[512:528] = b"\xff" * 16
    disk[2*512:2*512+2] = b"\xff\x03"  # 2 through 11 allocated
    root = bytearray(32)
    root[0] = 0x81
    struct.pack_into("<IQ", root, 20, 2, 2)
    root += entry("Users", 4, True) + entry(".anyos-versions", 6, True)
    disk[3*512:3*512+len(root)] = root
    disk[4*512:4*512+96] = entry("cut", 5, True)
    disk[5*512:5*512+96] = entry("a", 8)
    disk[6*512:6*512+96] = entry("a", 7, True)
    disk[8*512:10*512] = OLD
    return disk


def record(writes):
    log = bytearray(512)
    struct.pack_into("<QQQI", log, 0, 0x6a736677736872, 1, len(writes), 512)
    for sector, data in writes:
        flags = FLUSH if not data else 0
        log += struct.pack("<4Q", sector + START // 512, len(data) // 512, flags, 0).ljust(512, b"\0")
        log += data
    return log


COMMIT = (5, entry("a", 10).ljust(512, b"\0"))
VERSION = (7, entry("old", 8).ljust(512, b"\0"))


class TestCuts(unittest.TestCase):
    def run_log(self, writes, required=True, reorder=False):
        with tempfile.TemporaryDirectory() as tmp:
            image = Path(tmp) / "volume"
            log = Path(tmp) / "writes"
            image.write_bytes(fixture())
            log.write_bytes(record(writes))
            try:
                return replay(image, log, TARGET, OLD, NEW, START, required, reorder)
            finally:
                self.assertEqual(image.read_bytes(), fixture())

    def test_handover(self):
        writes = [(-1, b"x"*512), (10, NEW), (0, b""), COMMIT, (0, b""), VERSION]
        self.assertEqual(self.run_log(writes), (5, 2))

    def test_cache_can_publish_name_before_data_or_history_before_handover(self):
        barrier = (0, b"")
        with self.assertRaisesRegex(ValueError, "cut 3.*mixed"):
            self.run_log([(10, NEW), COMMIT, barrier, VERSION], reorder=True)
        with self.assertRaisesRegex(ValueError, "cut 4.*shared"):
            self.run_log([(10, NEW), barrier, COMMIT, VERSION], reorder=True)
        self.assertEqual(self.run_log([(10, NEW), barrier, COMMIT, barrier, VERSION],
                                      reorder=True), (5, 2))

    def test_torn_in_place_write_even_when_final_content_is_good(self):
        with self.assertRaisesRegex(ValueError, "cut 1.*mixed"):
            self.run_log([(8, NEW)], False)

    def test_double_owner_before_commit(self):
        with self.assertRaisesRegex(ValueError, "cut 3.*shared"):
            self.run_log([(10, NEW), VERSION, COMMIT])

    def test_free_cluster_in_history_at_last_write(self):
        with self.assertRaisesRegex(ValueError, "cut 5.*cluster 9 marked free"):
            self.run_log([(10, NEW), COMMIT, VERSION, (2, b"\x7f\x03".ljust(512, b"\0"))])

    def test_version_optional_on_space_pressure(self):
        self.assertEqual(self.run_log([(10, NEW), COMMIT], False), (4, 0))
        with self.assertRaisesRegex(ValueError, "missing final version"):
            self.run_log([(10, NEW), COMMIT])

    def test_old_alone_is_not_success(self):
        with self.assertRaisesRegex(ValueError, "never committed"):
            self.run_log([(10, NEW)], False)


if __name__ == "__main__":
    unittest.main()
