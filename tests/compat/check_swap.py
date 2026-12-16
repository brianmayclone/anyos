#!/usr/bin/env python3
"""Read-only check of a stopped tests/compat/run.py --pressure --keep-image guest.

This checks the default fresh mkimage layout, with contiguous /swap and
a contiguous allocation bitmap. It is intentionally not a general fsck.
"""
import argparse
from pathlib import Path
import struct


def require(cond, message):
    if not cond:
        raise ValueError(message)


def verify(image):
    def u32(b, off):
        return struct.unpack_from("<I", b, off)[0]

    def u64(b, off):
        return struct.unpack_from("<Q", b, off)[0]

    with image.open("rb") as f:
        def read(offset, length):
            f.seek(offset)
            data = f.read(length)
            require(len(data) == length, "short image read")
            return data

        # The anyOS partition follows the EFI system partition.
        part = u64(read(1024 + 128, 128), 32) * 512
        header = read(part, 512)
        require(header[3:11] == b"EXFAT   " and header[108:110] == bytes([9, 3]),
                "expected mkimage exFAT with 4 KiB clusters")
        size = 4096
        fat = part + 512 * u32(header, 80)
        heap = part + 512 * u32(header, 88)
        limit = u32(header, 92) + 2

        def cluster(n):
            require(2 <= n < limit, "invalid cluster")
            return heap + (n - 2) * size

        root = u32(header, 96)
        seen = set()
        bitmap = entry = None
        while 2 <= root < limit:
            require(root not in seen, "loop in root directory")
            seen.add(root)
            data = read(cluster(root), size)
            for i in range(0, size, 32):
                if data[i] == 0x81:
                    bitmap = cluster(u32(data, i + 20))
                if (data[i:i + 2] == b"\x85\x02" and i + 96 <= size and
                        data[i + 35] == 4 and data[i + 64] == 0xc1 and
                        data[i + 66:i + 74].decode("utf-16le").lower() == "swap"):
                    require(entry is None, "duplicate swap entry")
                    entry = data[i:i + 96]
            root = u32(read(fat + root * 4, 4), 0)

        require(entry and bitmap, "missing swap stream or bitmap")
        require(entry[4] & 4 and entry[32:34] == b"\xc0\x03",
                "expected a contiguous system stream")
        require(struct.unpack_from("<HHH", entry, 6) == (0, 0, 0x300),
                "swap owner, group or mode changed")
        checksum = 0
        for b in entry[:2] + entry[4:]:
            checksum = (((checksum >> 1) | (checksum << 15)) + b) & 0xffff
        require(checksum == int.from_bytes(entry[2:4], "little"), "bad entry checksum")
        valid, first, length = u64(entry, 40), u32(entry, 52), u64(entry, 56)
        require(valid == 0 and length == 256 * 1024 * 1024, "bad file lengths")
        stop = first + length // size
        require(first >= 2 and stop <= limit and not any(first <= c < stop for c in seen),
                "invalid extent or root directory overlap")
        bits = read(bitmap, (stop - 2 + 7) // 8)
        require(all(bits[i // 8] & (1 << (i % 8)) for i in range(first - 2, stop - 2)),
                "free cluster inside swap extent")
        # native-swap.c writes i ^ 0x1234abcd at the start of every page.
        # The filesystem must mask these bytes even though they reached disk.
        page = read(cluster(first) + size, size)
        require((u32(page, 0) ^ 0x1234abcd) < 800 * 256, "slot 1 missing native page data")
        print(f"SWAP_DISK_OK first={first} clusters={stop-first} length={length} valid={valid}",
              flush=True)
        return cluster(first) // 512


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    verify(parser.parse_args().image)
