# SPDX-License-Identifier: ISC
# PCI tables and firmware layout references are listed in docs/mediatek-wlan.md.
"""Offline inspection of PCIe MT792x firmware. No device or network access."""

from dataclasses import dataclass
from struct import Struct


@dataclass(frozen=True)
class Chip:
    name: str
    patch: str
    ram: str
    trailer_id: int


MT7921 = Chip("MT7921", "WIFI_MT7961_patch_mcu_1_2_hdr.bin", "WIFI_RAM_CODE_MT7961_1.bin", 0x0D)
MT7922 = Chip("MT7922", "WIFI_MT7922_patch_mcu_1_1_hdr.bin", "WIFI_RAM_CODE_MT7922_1.bin", 0x10)
MT7925 = Chip("MT7925", "mt7925/WIFI_MT7925_PATCH_MCU_1_1_hdr.bin",
              "mt7925/WIFI_RAM_CODE_MT7925_1_1.bin", 0x18)

PCI = {
    (0x14C3, 0x7961): MT7921,
    (0x14C3, 0x0608): MT7921,
    (0x14C3, 0x7922): MT7922,
    (0x14C3, 0x0616): MT7922,
    (0x0B48, 0x7922): MT7922,
    (0x14C3, 0x7925): MT7925,
    (0x14C3, 0x0717): MT7925,
}


def identify(vendor: int, device: int, class_code: int) -> Chip | None:
    """Full 24-bit PCI class code. None of these IDs restrict the subsystem."""
    if class_code >> 8 != 0x0280:
        return None
    return PCI.get((vendor, device))


# Patch tables use big-endian fields. RAM descriptors precede a little-endian
# trailer, and payloads precede both tables. Never cast unaligned input.
PATCH = Struct(">16x4s24xI48x")
SECTION = Struct(">5I44x")
TRAILER = Struct("<BxBB32x")
REGION = Struct("<16xIIB15x")
NON_DOWNLOAD = 0x40


def check_extent(offset: int, length: int, limit: int) -> None:
    if length == 0 or offset + length > limit:
        raise ValueError("empty or out-of-range extent")


def patch_sections(blob: bytes) -> int:
    if len(blob) < PATCH.size:
        raise ValueError("short patch header")
    platform, count = PATCH.unpack_from(blob)
    start = PATCH.size + count * SECTION.size
    if platform != b"ALPS" or not count or start > len(blob):
        raise ValueError("invalid patch table")
    # The captured PCIe images have ordered, non-overlapping sections.
    for index in range(count):
        kind, offset, size, target, length = SECTION.unpack_from(blob, PATCH.size + index * SECTION.size)
        if kind & 0xFFFF != 2 or offset < start or length > size:
            raise ValueError("invalid patch section")
        check_extent(offset, size, len(blob))
        check_extent(target, length, 1 << 32)
        start = offset + size
    return count


def ram_regions(chip: Chip, blob: bytes) -> int:
    if len(blob) < TRAILER.size:
        raise ValueError("short RAM trailer")
    family, count, version = TRAILER.unpack_from(blob, len(blob) - TRAILER.size)
    table = len(blob) - TRAILER.size - count * REGION.size
    if family != chip.trailer_id or version != 2 or not count or table < 0:
        raise ValueError("unexpected RAM image or invalid region table")
    offset = 0
    downloads = 0
    for index in range(count):
        target, size, flags = REGION.unpack_from(blob, table + index * REGION.size)
        check_extent(offset, size, table)
        offset += size
        if not flags & NON_DOWNLOAD:
            check_extent(target, size, 1 << 32)
            downloads += 1
    # Vendor metadata can occupy the gap between the payload and table.
    if not downloads:
        raise ValueError("RAM image has no downloadable region")
    return downloads
