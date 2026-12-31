# SPDX-License-Identifier: MIT
"""One private MBR type 06 volume for the FAT16 stick test."""
import re
import shutil
import struct

START = 2048
SECTOR = 512
TAIL = b"after FAT16".ljust(SECTOR, b"\xa5")


def prefix(size):
    data = bytearray(START * SECTOR)
    # LBA start and size are authoritative. Use saturated legacy CHS fields.
    struct.pack_into("<B3sB3sII", data, 446, 0, b"\xfe\xff\xff", 6,
                     b"\xfe\xff\xff", START, size // SECTOR)
    data[510:512] = b"\x55\xaa"
    return data


class Partition:
    def __init__(self, volume):
        self.image = volume.with_suffix(".mbr")
        self.size = volume.stat().st_size
        with volume.open("rb") as source:
            boot = source.read(SECTOR)
            if (self.size % SECTOR or not self.size or boot[510:] != b"\x55\xaa"
                    or int.from_bytes(boot[28:32], "little") != START):
                raise ValueError("expected FAT boot sector with matching hidden sector count")
            source.seek(0)
            with self.image.open("xb") as disk:
                disk.write(prefix(self.size))
                shutil.copyfileobj(source, disk)
                disk.write(TAIL)

    def extract(self, output):
        # Use the original extent even if the guest changed the table.
        with self.image.open("rb") as disk:
            if disk.read(START * SECTOR) != prefix(self.size):
                raise ValueError("changed MBR or partition gap")
            data = disk.read(self.size)
            if len(data) != self.size or disk.read(len(TAIL) + 1) != TAIL:
                raise ValueError("changed partition boundary")
        with output.open("xb") as volume:
            volume.write(data)
        return output


def mounted_partition(log):
    volumes = list(re.finditer(rb"vfs: (/Volumes/disk([0-9]+)p1) has Fat16\b", log))
    if len(volumes) != 1:
        raise ValueError("expected one FAT16 first partition")
    volume = volumes[0]
    disk = int(volume[2])
    if not 12 <= disk <= 25:
        raise ValueError("expected a USB disk number")
    name = b"sd" + bytes([ord("a") + disk]) + b"1"
    mounted = list(re.finditer(rb"\[auto-mount\] ([^ ]+) -> " + volume[1] + rb" \([0-9]+\)", log))
    if len(mounted) != 1 or mounted[0].start() < volume.end() or mounted[0][1] != name:
        raise ValueError("missing FAT16 partition auto-mount")
    return volume[1].decode()
