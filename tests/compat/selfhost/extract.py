#!/usr/bin/env python3
"""Extract an LXE build result from a stopped, raw anyOS UEFI test image."""
import argparse
from pathlib import Path
import struct
from typing import NamedTuple


def require(condition, message):
    if not condition:
        raise ValueError(message)


def extract(image, guest_path, output):
    """Stream mkimage's second partition, including fragmented exFAT files."""
    return _access(image, guest_path, output)


def entry_type(image, guest_path):
    """Return file, directory or None without extracting guest content."""
    return _access(image, guest_path, None)


class EntryMetadata(NamedTuple):
    name: str
    uid: int
    gid: int
    mode: int


def entry_metadata(image, guest_path):
    """Stored basename and native ownership bits for an anyOS exFAT entry."""
    return _access(image, guest_path, None, metadata=True)


def directory_entries(image, guest_path):
    """Return all live names including duplicates, or None for a missing directory."""
    return _access(image, guest_path, None, listing=True)


def _access(image, guest_path, output, *, metadata=False, listing=False):
    with image.open("rb") as disk:
        def read(offset, length):
            disk.seek(offset)
            data = disk.read(length)
            require(len(data) == length, "truncated disk image")
            return data

        require(read(512, 8) == b"EFI PART", "expected a GPT disk")
        start, end = struct.unpack("<QQ", read(1024 + 128 + 32, 16))
        require(start < end and 512 * (end + 1) <= image.stat().st_size, "invalid OS partition")
        base = 512 * start
        boot = read(base, 512)
        require(boot[3:11] == b"EXFAT   " and boot[108:110] == bytes([9, 3]),
                "expected mkimage exFAT with 4 KiB clusters")
        fat, sectors, heap, count, root = struct.unpack_from("<5I", boot, 80)
        require((count + 2) * 4 <= sectors * 512 and fat + sectors <= heap
                and heap + 8 * count <= end + 1 - start, "invalid cluster geometry")
        table = read(base + fat * 512, (count + 2) * 4)
        heap = base + heap * 512

        def blocks(first, length, contiguous, initialized=None):
            seen = bytearray((count + 7) // 8)
            cluster = first
            while length is None or length > 0:
                require(2 <= cluster < count + 2, "short or invalid cluster chain")
                index, bit = divmod(cluster - 2, 8)
                require(not seen[index] & (1 << bit), "cluster loop")
                seen[index] |= 1 << bit
                size = 4096 if length is None else min(4096, length)
                # Validate the entire allocation without reading the unwritten tail.
                take = size if initialized is None else min(size, initialized)
                if take:
                    yield read(heap + (cluster - 2) * 4096, take)
                if initialized is not None:
                    initialized -= take
                if length is not None:
                    length -= size
                cluster = cluster + 1 if contiguous else struct.unpack_from("<I", table, cluster * 4)[0]
                if length is None and cluster >= 0xfffffff8:
                    break

        def contents(directory):
            entries = (block[i:i + 32] for block in blocks(*directory)
                       for i in range(0, len(block), 32))
            for entry in entries:
                if entry[0] == 0:
                    break
                if entry[0] != 0x85:
                    continue
                extra = [next(entries, b"") for _ in range(entry[1])]
                require(len(extra) >= 2 and all(len(e) == 32 for e in extra)
                        and extra[0][0] == 0xc0, "invalid directory entry")
                stream = extra[0]
                raw = b"".join(e[2:] for e in extra[1:] if e[0] == 0xc1)
                stored = raw[:stream[3] * 2].decode("utf-16le")
                yield stored, entry, stream

        def lookup(directory, name):
            for stored, entry, stream in contents(directory):
                if stored.casefold() == name.casefold():
                    # Native uid/gid/mode, as read by kernel/src/fs/exfat.rs.
                    info = EntryMetadata(stored, *struct.unpack_from("<HHH", entry, 6)) if metadata else None
                    first, length = struct.unpack_from("<IQ", stream, 20)
                    valid, = struct.unpack_from("<Q", stream, 8)
                    # mkimage encodes FAT-chained directories with zero stream
                    # length. Walk their FAT chain just like the volume root.
                    if entry[4] & 0x10 and not length and not valid and not stream[1] & 2:
                        return (first, None, False), None, True, info
                    # A file may have no initialized bytes. The final truncate
                    # supplies zeros between ValidDataLength and DataLength.
                    require(valid <= length <= count * 4096, "invalid stream length")
                    require(not (entry[4] & 0x10) or length > 0, "empty directory stream")
                    return (first, length, bool(stream[1] & 2)), valid, bool(entry[4] & 0x10), info
            return None

        current, directory, info = (root, None, False), True, None
        for part in ([] if listing and guest_path == "/" else guest_path.strip("/").split("/")):
            require(directory and part not in ("", ".", ".."), "invalid guest path")
            entry = lookup(current, part)
            if entry is None:
                if output is None:
                    return None
                raise FileNotFoundError(part)
            current, valid, directory, info = entry
            if directory:
                require(valid == current[1], "partially initialized directory")
        if listing:
            require(directory, "expected a directory")
            return [name for name, _, _ in contents(current)]
        if metadata:
            return info
        if output is None:
            return "directory" if directory else "file"
        require(not directory, "expected a file")
        with output.open("xb") as dest:
            try:
                for chunk in blocks(*current, initialized=valid):
                    if chunk.count(0) == len(chunk):
                        dest.seek(len(chunk), 1)
                    else:
                        dest.write(chunk)
                    valid -= len(chunk)
                require(valid == 0, "incomplete file")
                dest.truncate(current[1])
                dest.flush()
            except BaseException:
                output.unlink()
                raise
        return current[1]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("disk", type=Path)
    parser.add_argument("guest_path", help="absolute anyOS path, including the LXE rootfs prefix")
    parser.add_argument("output", type=Path, help="host file to create, must not exist")
    args = parser.parse_args()
    size = extract(args.disk, args.guest_path, args.output)
    print(f"Extracted {size} bytes to {args.output}")
