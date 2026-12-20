"""Read a raw anyOS UEFI disk after native-directory and sync in a disposable guest."""
import mmap
import struct
import sys


def check(disk):
    def number(pos, fmt="I"):
        return struct.unpack_from("<" + fmt, disk, pos)[0]

    base = 512 * number(1024 + 128 + 32, "Q")
    assert disk[base + 3:base + 11] == b"EXFAT   "
    sector = 1 << disk[base + 108]
    size = sector << disk[base + 109]
    fat = base + sector * number(base + 80)
    heap = base + sector * number(base + 88)

    def entries(cluster):
        seen = set()
        while cluster < 0xfffffff8:
            assert 2 <= cluster < number(base + 92) + 2 and cluster not in seen
            seen.add(cluster)
            start = heap + (cluster - 2) * size
            for pos in range(start, start + size, 32):
                if disk[pos] == 0:
                    return
                if disk[pos] == 0x85:
                    end = pos + 32 * (1 + disk[pos + 1])
                    name = b"".join(disk[p + 2:p + 32] for p in range(pos + 64, end, 32)
                                    if disk[p] == 0xc1)
                    yield name[:2 * disk[pos + 35]].decode("utf-16le"), pos
            cluster = number(fat + 4 * cluster)

    cluster = number(base + 96)
    for part in ("Users", "Shared", "growth-test"):
        pos = next(p for name, p in entries(cluster) if name == part)
        cluster = number(pos + 52)
    def verify_set(pos):
        checksum = 0
        for i in range(32 * (1 + disk[pos + 1])):
            if i not in (2, 3):
                checksum = (((checksum >> 1) | (checksum << 15)) + disk[pos + i]) & 0xffff
        assert checksum == number(pos + 2, "H")

    verify_set(pos)
    assert not disk[pos + 33] & 2
    names = []
    for name, child in entries(cluster):
        verify_set(child)
        names.append(name)
    expected = [f"{i:03d}" + ("-mixed-length-file.txt" if i % 2 else "") for i in range(470)]
    assert sorted(names) == expected, len(names)
    seen = set()
    while cluster < 0xfffffff8:
        assert 2 <= cluster < number(base + 92) + 2 and cluster not in seen
        seen.add(cluster)
        cluster = number(fat + 4 * cluster)
    assert len(seen) > 1
    assert number(pos + 40, "Q") == number(pos + 56, "Q") == len(seen) * size
    print(f"{len(names)} files, {len(seen)} clusters, {len(seen) * size} bytes, checksum OK")


if __name__ == "__main__":
    with open(sys.argv[1], "rb") as src, mmap.mmap(src.fileno(), 0, access=mmap.ACCESS_READ) as data:
        check(data)
