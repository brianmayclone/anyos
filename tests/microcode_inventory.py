"""Offline checks with synthetic headers only."""
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools.microcode_inventory import amd, intel


def intel_record():
    record = bytearray(2048)
    struct.pack_into("<6I", record, 0, 1, 2, 0, 3, 0xfffffff9, 1)
    return record


def amd_record():
    return (struct.pack("<3I", 0x414d44, 0, 16) +
            struct.pack("<IIIHH", 123, 0, 0, 1, 0) +
            struct.pack("<II4xI16xH38x", 1, 64, 42, 1))


class Inventory(unittest.TestCase):
    def test_concatenated_intel(self):
        rows = intel(intel_record() * 2)
        self.assertEqual([row["offset"] for row in rows], [0, 2048])

    def test_intel_corruption(self):
        record = intel_record()
        record[-1] = 1
        self.assertRaises(ValueError, intel, record)

    def test_amd_equivalence(self):
        self.assertEqual(amd(amd_record())[0]["signatures"], [123])
        changed = bytearray(amd_record())
        changed[60] = 2
        self.assertRaises(ValueError, amd, changed)

    def test_reject_truncation(self):
        for parse, data in [(amd, amd_record()), (intel, intel_record())]:
            for n in range(len(data)):
                self.assertRaises(ValueError, parse, data[:n])


if __name__ == "__main__":
    unittest.main()
