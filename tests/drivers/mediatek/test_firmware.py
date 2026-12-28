# SPDX-License-Identifier: MIT
"""Run with python3 -m unittest discover -s tests/drivers/mediatek."""

import unittest
from model import MT7921, MT7922, MT7925, identify, patch_sections, ram_regions


def word(value, order="big"):
    return value.to_bytes(4, order)


def patch():
    header = bytearray(96)
    header[16:20] = b"ALPS"
    header[44:48] = word(2)
    for pos in (224, 232):
        header.extend(word(0x30002) + word(pos) + word(8) + word(0x900000 + pos) + word(8) + bytes(44))
    return header + bytes(16)


def ram():
    body = bytearray(12)
    for addr, flags in ((0x910000, 32), (0, 64)):
        body.extend(bytes(16) + word(addr, "little") + word(6, "little") + bytes([flags]) + bytes(15))
    return body + bytes([0x0D, 1, 2, 2]) + bytes(32)


class FirmwareTest(unittest.TestCase):
    def test_pci_families(self):
        for chip, devices in ((MT7921, (0x7961, 0x0608)), (MT7922, (0x7922, 0x0616)),
                              (MT7925, (0x7925, 0x0717))):
            for device in devices:
                self.assertIs(identify(0x14C3, device, 0x028000), chip)
        self.assertIs(identify(0x0B48, 0x7922, 0x028000), MT7922)
        for vendor, device, kind in ((0x0B48, 0x7925, 0x028000), (0x14C3, 0x7920, 0x028000),
                                     (0x14C3, 0x7961, 0x020000), (0x14C3, 0x7921, 0x028000)):
            self.assertIsNone(identify(vendor, device, kind))

    def test_patch(self):
        self.assertEqual(patch_sections(patch()), 2)
        for pos, value in ((16, 0), (44, 0), (44, 0xFFFFFFFF), (96, 1), (100, 223),
                           (104, 0), (108, 0xFFFFFFFE), (112, 9), (164, 231), (168, 9)):
            with self.subTest(pos=pos, value=value), self.assertRaises(ValueError):
                data = patch()
                data[pos:pos + 4] = word(value)
                patch_sections(data)

    def test_ram(self):
        self.assertEqual(ram_regions(MT7921, ram()), 1)
        for chip in (MT7922, MT7925):
            with self.assertRaises(ValueError):
                ram_regions(chip, ram())
        for pos, value in ((28, 0xFFFFFFFF), (32, 0), (32, 13), (72, 7)):
            with self.subTest(pos=pos), self.assertRaises(ValueError):
                data = ram()
                data[pos:pos + 4] = word(value, "little")
                ram_regions(MT7921, data)
        for pos, value in ((36, 64), (94, 0), (94, 255), (95, 1)):
            with self.subTest(pos=pos), self.assertRaises(ValueError):
                data = ram()
                data[pos] = value
                ram_regions(MT7921, data)

    def test_truncation(self):
        for check, data in ((patch_sections, patch()), (lambda b: ram_regions(MT7921, b), ram())):
            for length in range(len(data)):
                with self.subTest(length=length), self.assertRaises(ValueError):
                    check(data[:length])
