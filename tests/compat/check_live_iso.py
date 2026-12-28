#!/usr/bin/env python3
"""Check the volume of the live system on installer media.

Puts the exFAT volume together from its parts as the kernel does, and checks
that every cluster belongs to exactly one file and the bitmap knows it.
"""

import mmap
import pathlib
import struct
import sys
import zlib

CLUSTER = 4096


class Volume:
    def __init__(self, disc, description):
        assert description[:8] == b"ANYLIVE1", "missing description"
        crc, = struct.unpack_from("<I", description, 8)
        blocks, clusters, count = struct.unpack_from("<III", description, 28)
        end = 40 + 12 * count
        assert zlib.crc32(description[12:end]) == crc, "wrong checksum"
        self.disc = disc
        self.blocks = blocks
        self.clusters = clusters
        self.segments = [struct.unpack_from("<III", description, 40 + 12 * i) for i in range(count)]
        last = 0
        for start, size, lba in self.segments:
            assert start >= last and start + size <= blocks
            assert (lba + size * 2) * 2048 <= len(disc)
            last = start + size

    def read(self, offset, size):
        out = bytearray()
        while size:
            block, skip = divmod(offset, CLUSTER)
            part = min(size, CLUSTER - skip)
            for start, count, lba in self.segments:
                if start <= block < start + count:
                    at = lba * 2048 + (block - start) * CLUSTER + skip
                    out += self.disc[at:at + part]
                    break
            else:
                out += bytes(part)
            offset += part
            size -= part
        return bytes(out)


def main():
    path = pathlib.Path(sys.argv[1])
    with path.open("rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as disc:
        root_lba, = struct.unpack_from("<I", disc, 16 * 2048 + 156 + 2)
        root_size, = struct.unpack_from("<I", disc, 16 * 2048 + 156 + 10)
        entries = {}
        at = root_lba * 2048
        while at < root_lba * 2048 + root_size:
            if not disc[at]:
                at = (at // 2048 + 1) * 2048
                continue
            name = disc[at + 33:at + 33 + disc[at + 32]]
            entries[name] = struct.unpack_from("<I", disc, at + 2)[0]
            at += disc[at]
        lba = entries[b"LIVE.MAP;1"]
        volume = Volume(disc, disc[lba * 2048:lba * 2048 + 2048])
        check(volume)


def check(volume):
    boot = volume.read(0, 512)
    assert boot[3:11] == b"EXFAT   " and boot[108] == 9 and boot[109] == 3
    fat, _, heap, clusters, root = struct.unpack_from("<IIIII", boot, 80)
    assert heap % 8 == 0 and volume.clusters <= clusters
    assert struct.unpack_from("<Q", boot, 72)[0] // 8 == volume.blocks
    links = volume.read(fat * 512, (volume.clusters + 2) * 4)
    owner = {}

    def content(cluster):
        return volume.read(heap * 512 + (cluster - 2) * CLUSTER, CLUSTER)

    def take(first, size, contiguous, name):
        result, cluster = [], first
        for _ in range((size + CLUSTER - 1) // CLUSTER):
            assert 2 <= cluster < volume.clusters + 2, f"{name} leaves the volume"
            assert cluster not in owner, f"{name} shares a cluster with {owner[cluster]}"
            owner[cluster] = name
            result.append(cluster)
            cluster = cluster + 1 if contiguous else struct.unpack_from("<I", links, cluster * 4)[0]
        return result

    def chain(first):
        count, cluster = 0, first
        while cluster < 0xFFFFFFF8:
            count += 1
            cluster, = struct.unpack_from("<I", links, cluster * 4)
        return count * CLUSTER

    files = {}
    bitmap = None
    folders = [("", root, chain(root), False)]
    while folders:
        folder, first, size, contiguous = folders.pop()
        data = b"".join(content(c) for c in take(first, size, contiguous, folder + "/"))
        at = 0
        while at < len(data) and data[at]:
            kind = data[at]
            if kind in (0x81, 0x82):
                first, size = struct.unpack_from("<IQ", data, at + 20)
                used = take(first, size, False, f"table {kind:#x}")
                if kind == 0x81:
                    bitmap = b"".join(content(c) for c in used)
            if kind != 0x85:
                at += 32
                continue
            entry = data[at:at + 32 * (data[at + 1] + 1)]
            total = 0
            for i, byte in enumerate(entry):
                if i not in (2, 3):
                    total = (((total << 15) | (total >> 1)) + byte) & 0xFFFF
            assert total == struct.unpack_from("<H", entry, 2)[0], "wrong checksum of a name"
            units = b"".join(entry[i + 2:i + 32] for i in range(64, len(entry), 32))
            name = folder + "/" + units[:entry[35] * 2].decode("utf-16-le")
            attributes, uid, gid, mode = struct.unpack_from("<HHHH", entry, 4)
            first, size = struct.unpack_from("<IQ", entry, 52)
            assert name not in files, f"{name} is there twice"
            files[name] = (attributes, uid, gid, mode, size)
            if attributes & 0x10:
                folders.append((name, first, size, bool(entry[33] & 2)))
            elif size:
                take(first, size, bool(entry[33] & 2), name)
            at += len(entry)

    used = {i + 2 for i in range(volume.clusters) if bitmap[i // 8] >> (i % 8) & 1}
    assert used == set(owner), "the bitmap is wrong"
    assert not any(bitmap[(volume.clusters + 7) // 8:]), "clusters in use that the medium lacks"

    for name in ("/System/live", "/System/init", "/System/users/passwd", "/Applications/Installer.app/Installer"):
        assert name in files, f"{name} is missing"
    assert files["/Users/live"][1:4] == files["/Users/live/.config"][1:4] == (1000, 1000, 0xF00)
    assert files["/System/users/perm"][1:4] == (0, 0, 0xF00)
    homes = {name.split("/")[2] for name in files if name.startswith("/Users/")}
    assert homes == {"Shared", "live", "settings"}, f"unexpected folders in /Users: {homes}"
    print(f"Live volume verified: {len(files)} entries, {len(used)} clusters in use")


if __name__ == "__main__":
    main()
