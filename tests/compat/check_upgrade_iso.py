#!/usr/bin/env python3
"""Verify every offline update record against actual ISO extents, without extracting the payload."""
import hashlib
from pathlib import Path
import subprocess
import sys


def verify(image):
    report = subprocess.check_output(
        ["xorriso", "-indev", str(image), "-find", "/", "-type", "f", "-exec", "report_lba", "--"],
        text=True,
    )
    extents = {}
    for line in report.splitlines():
        if line.startswith("File data lba:"):
            _, block, _, length, quoted = line.split(",", 4)
            path = quoted.strip()[1:-1].lower()
            assert path not in extents, path
            extents[path] = (int(block) * 2048, int(length))

    with image.open("rb") as source:
        def read(name):
            offset, length = extents[name.lower()]
            source.seek(offset)
            data = source.read(length)
            assert len(data) == length
            return data

        header, *records = read("/install/update.manifest").decode("ascii").splitlines()
        magic, arch, version, total = header.split("\t")
        assert (magic, arch) == ("ANYOS-1", "x86_64")
        assert version == read("/System/version").decode("ascii").strip()
        assert 0 < len(records) <= 8192
        seen = set()
        size = 0
        for line in records:
            digest, length, path = line.split("\t")
            key = path.lower()
            assert key not in seen and key.startswith(("/system/", "/applications/", "/libraries/"))
            assert key.split("/")[1:3] not in [["system", part] for part in
                ("users", "settings", "var", "sysdb", "etc", "env")] + [["libraries", "sources"]]
            seen.add(key)
            data = read(path)
            assert len(data) == int(length) and hashlib.sha256(data).hexdigest() == digest, path
            size += len(data)
        assert size == int(total)
        assert path == "/System/krnl64"
        assert {"/system/version", "/system/boot/bootx64.efi"} <= seen
        assert "/install/anyos-x86_64.payload" not in extents
        print(f"Verified {len(records)} update files for {version} ({size} bytes)")


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
