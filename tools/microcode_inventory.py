#!/usr/bin/env python3
"""Read-only inventory of vendor microcode inputs for release preparation.

No firmware is installed. The record checks here detect malformed containers.
An authenticated source and a platform-specific boot-time check are still required.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def checksum(data):
    require(len(data) % 4 == 0, "unaligned data")
    return sum(word for word, in struct.iter_unpack("<I", data)) & 0xffffffff


def intel(data):
    rows = []
    offset = 0
    while offset < len(data):
        require(len(data) - offset >= 48, "short Intel header")
        version, rev, _, sig, check, loader, flags, size, total = struct.unpack_from("<9I", data, offset)
        require(version == loader == 1 and rev, "unsupported Intel record")
        if not size and not total:
            size, total = 2000, 2048
        end = offset + total
        body = offset + 48 + size
        require(size and total % 1024 == 0 and body <= end <= len(data), "bad Intel length")
        require(checksum(data[offset:body]) == 0, "bad Intel checksum")
        signatures = [(sig, flags)]
        if body < end:
            require(end - body >= 20, "short signature table")
            count, = struct.unpack_from("<I", data, body)
            require(count and end - body == 20 + count * 12, "invalid signature count")
            require(checksum(data[body:end]) == 0, "bad extended checksum")
            for cpu, mask, extra in struct.iter_unpack("<3I", data[body + 20:end]):
                require((cpu + mask + extra - sig - flags - check) % (1 << 32) == 0,
                        "bad alternate signature checksum")
                signatures.append((cpu, mask))
        for cpu, mask in signatures:
            rows.append(dict(signature=cpu, platform_mask=mask, revision=rev,
                             offset=offset, length=total))
        offset = end
    require(rows, "empty Intel file")
    return rows


def amd(data):
    require(len(data) >= 12, "short AMD container")
    magic, section, size = struct.unpack_from("<III", data)
    require(magic == 0x414d44 and section == 0, "bad AMD header")
    pos = 12 + size
    require(size and not size % 16 and pos <= len(data), "bad equivalence table")
    cpus = {}
    for sig, _, _, equiv, _ in struct.iter_unpack("<IIIHH", data[12:pos]):
        if sig and equiv:
            cpus.setdefault(equiv, []).append(sig)
    rows = []
    while pos < len(data):
        require(len(data) - pos >= 8, "short AMD section")
        kind, length = struct.unpack_from("<II", data, pos)
        pos += 8
        require(kind == 1 and 64 <= length <= len(data) - pos, "bad AMD patch length")
        rev, = struct.unpack_from("<I", data, pos + 4)
        equiv, = struct.unpack_from("<H", data, pos + 24)
        require(rev and equiv in cpus, "unknown AMD processor equivalence")
        rows.append(dict(equivalence=equiv, signatures=cpus[equiv], revision=rev,
                         offset=pos, length=length))
        pos += length
    require(rows, "no AMD patches")
    return rows


def inventory(path):
    with path.open("rb") as stream:
        limit = 16 << 20
        data = stream.read(limit + 1)
    require(len(data) <= limit, "oversized container")
    vendor = "AMD" if data.startswith(b"DMA\0") else "Intel"
    rows = amd(data) if vendor == "AMD" else intel(data)
    return dict(vendor=vendor, sha256=hashlib.sha256(data).hexdigest(), records=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    output = []
    for path in args.files:
        try:
            output.append(inventory(path))
        except (ValueError, OSError) as exc:
            sys.exit(f"{path.name}: {exc}")
    json.dump(output, sys.stdout, indent=2)
    print()
