#!/usr/bin/env python3
"""Exercise fresh-overlay injection and byte-compare with an independent reader."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from common_base import DISK, ROOT, overlay
from overlay_files import inject
from selfhost.extract import extract


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, default=ROOT / "clean")
    args = parser.parse_args()
    base = args.base.resolve(strict=True)
    raw = base / DISK
    with tempfile.TemporaryDirectory(dir=ROOT) as temp:
        work = Path(temp)
        tree = work / "fixture"
        tree.mkdir()
        # Force multiple directory clusters with mixed-length names.
        for i in range(120):
            (tree / f"Long fixture entry {i}.txt").write_bytes(str(i).encode() * 4000)
        files = [(tree, "/System/var/overlay-test/items"),
                 (tree / "Long fixture entry 0.txt", "/System/bin/wxe"),
                 (tree / "Long fixture entry 1.txt", "/System/bin/extra.exe")]
        disk = work / "overlay.qcow2"
        overlay(base, disk, files)
        try:
            inject(raw, disk, files)
        except ValueError as exc:
            if "fresh overlay" not in str(exc):
                raise
        else:
            raise AssertionError("accepted a previously written overlay")
        # This one-off regression check needs space for a sparse raw copy.
        # Normal guest runs boot the overlay directly.
        readback = work / "readback.img"
        subprocess.run(["qemu-img", "convert", "-f", "qcow2", "-O", "raw", disk, readback], check=True)
        for src, dst in [*files[1:], (base / "sysroot/System/bin/wxeui", "/System/bin/wxeui"),
                         *((p, files[0][1] + "/" + p.name) for p in tree.iterdir())]:
            out = work / "readback.bin"
            extract(readback, dst, out)
            if out.read_bytes() != src.read_bytes():
                raise AssertionError(f"unexpected contents at {dst}")
            out.unlink()
    with raw.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != json.loads((base / "manifest.json").read_text())["sha256"]:
            raise AssertionError("published image checksum changed")
    print("PASS overlay replacement, nested directories, adjacent files and base checksum")


if __name__ == "__main__":
    main()
