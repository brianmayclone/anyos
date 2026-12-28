#!/usr/bin/env python3
# Copyright (c) 2024-2026 Christian Moeller
#
# This project is open source and community-driven.
# Contributions are welcome! See README.md for details.
#
# SPDX-License-Identifier: MIT
"""Replace /System/etc/network/interfaces in a finished disk image, in place.

Used by run.sh --ip. Nothing is compiled and only a few sectors are written.
Usage: image_network.py IMAGE CONFIG
Exit code 3: the image already has this configuration.
"""
import fcntl
import os
import struct
import sys

PATH = ("System", "etc", "network", "interfaces")
SECTOR = 512


class Volume:
    def __init__(self, image, start):
        self.image, self.start = image, start * SECTOR
        boot = self.read(self.start, SECTOR)
        if boot[3:11] != b"EXFAT   ":
            raise ValueError("no exFAT file system")
        fat, _, heap, self.count, self.root = struct.unpack_from("<5I", boot, 80)
        shift = boot[108]
        self.fat = self.start + (fat << shift)
        self.heap = self.start + (heap << shift)
        self.size = 1 << (shift + boot[109])

    def read(self, offset, length):
        self.image.seek(offset)
        data = self.image.read(length)
        if len(data) != length:
            raise ValueError("the image ends too early")
        return data

    def offset(self, cluster):
        if not 2 <= cluster < self.count + 2:
            raise ValueError("invalid cluster")
        return self.heap + (cluster - 2) * self.size

    def clusters(self, first, contiguous, length):
        """Clusters of a file or directory. The root has no known length."""
        limit = self.count if length is None else -(-length // self.size)
        cluster = first
        for _ in range(limit):
            yield cluster
            if contiguous:
                cluster += 1
            else:
                cluster, = struct.unpack("<I", self.read(self.fat + cluster * 4, 4))
                if cluster >= 0xFFFFFFF8:
                    return

    def find(self, directory, name):
        """(offsets of the entries, entries) of a name in a directory"""
        places, data = [], b""
        for cluster in self.clusters(*directory):
            base = self.offset(cluster)
            places += range(base, base + self.size, 32)
            data += self.read(base, self.size)
        i = 0
        while i < len(places) and data[i * 32]:
            if data[i * 32] != 0x85:
                i += 1
                continue
            n = data[i * 32 + 1] + 1
            entries = bytearray(data[i * 32:(i + n) * 32])
            text = b"".join(entries[k + 2:k + 32] for k in range(64, len(entries), 32))
            if text[:entries[35] * 2].decode("utf-16-le", "replace").lower() == name.lower():
                return places[i:i + n], entries
            i += n
        raise ValueError(f"{'/'.join(PATH)} is not in the image")


def data_partition(image):
    """First sector of the partition with the system"""
    image.seek(SECTOR)
    header = image.read(SECTOR)
    if header[:8] != b"EFI PART":
        return 128   # BIOS image, --fs-start in cmake/Targets.cmake
    table, count, size = struct.unpack_from("<QII", header, 72)
    image.seek(table * SECTOR)
    entries = image.read(count * size)
    for i in range(count):
        entry = entries[i * size:(i + 1) * size]
        if entry[56:128].decode("utf-16-le", "replace").rstrip("\0") == "anyOS Data":
            return struct.unpack_from("<Q", entry, 32)[0]
    raise ValueError("no partition named anyOS Data")


def stream(entries):
    """(first cluster, contiguous, length)"""
    return (struct.unpack_from("<I", entries, 52)[0], bool(entries[33] & 2),
            struct.unpack_from("<Q", entries, 56)[0])


def replace(image, new):
    volume = Volume(image, data_partition(image))
    place = (volume.root, False, None)
    for name in PATH:
        places, entries = volume.find(place, name)
        place = stream(entries)
    first, _, length = place
    if not 0 < length <= volume.size or len(new) > volume.size:
        raise ValueError("the configuration does not fit into its cluster")
    if volume.read(volume.offset(first), length) == new:
        return False
    image.seek(volume.offset(first))
    image.write(new.ljust(volume.size, b"\0"))
    struct.pack_into("<Q", entries, 40, len(new))   # ValidDataLength
    struct.pack_into("<Q", entries, 56, len(new))   # DataLength
    checksum = 0
    for i, byte in enumerate(entries):
        if i not in (2, 3):
            checksum = ((checksum << 15 | checksum >> 1) + byte) & 0xFFFF
    struct.pack_into("<H", entries, 2, checksum)
    for i, offset in enumerate(places):
        image.seek(offset)
        image.write(entries[i * 32:(i + 1) * 32])
    return True


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    with open(sys.argv[2], "rb") as file:
        new = file.read()
    try:
        times = os.stat(sys.argv[1])
        with open(sys.argv[1], "r+b") as image:
            # QEMU holds locks in this range while a VM uses the image.
            fcntl.lockf(image, fcntl.LOCK_EX | fcntl.LOCK_NB, 200, 100)
            changed = replace(image, new)
        # Keep the time, or Ninja takes an old image for a new one.
        os.utime(sys.argv[1], ns=(times.st_atime_ns, times.st_mtime_ns))
    except BlockingIOError:
        sys.exit("Error: the disk image is in use, is anyOS still running?")
    except (OSError, ValueError, struct.error) as error:
        sys.exit(f"Error: cannot change the network configuration: {error}")
    sys.exit(0 if changed else 3)


if __name__ == "__main__":
    main()
