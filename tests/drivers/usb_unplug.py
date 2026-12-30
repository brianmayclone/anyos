#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Private FAT media and host checks for USB storage removal during a copy.

Run directly for a host-only check. No input disk or guest is needed.
"""
from contextlib import contextmanager
from pathlib import Path
import subprocess
import tempfile

from fat_files import add, files

SECTORS = 4096
OLD = b"anyOS detached source sector"
NEW = b"anyOS replacement source sector"


def payload(marker):
    return b"".join(marker + i.to_bytes(4, "little").ljust(512 - len(marker), b"\0")
                    for i in range(SECTORS))


@contextmanager
def media():
    with tempfile.TemporaryDirectory(prefix="usb-unplug-") as work:
        pair = Path(work) / "old.img", Path(work) / "new.img"
        for image, marker in zip(pair, (OLD, NEW)):
            with image.open("xb") as disk:
                disk.truncate(32 << 20)
            subprocess.run(["mkfs.fat", "-F", "16", "-s", "8", "-n", image.stem.upper(), image],
                           stdout=subprocess.DEVNULL, check=True)
            add(image, "SOURCE.BIN", payload(marker))
        yield pair


def partial_copy(image):
    # The source already contains one marker in every sector. Do not follow
    # either FAT while the guest is writing or after an unclean removal.
    count = image.read_bytes().count(OLD) - SECTORS
    return 0 < count < SECTORS


def check_replacement(image):
    # Also look outside allocated files for late writes from the old medium.
    if OLD in image.read_bytes():
        raise ValueError("old data on replacement")
    subprocess.run(["fsck.fat", "-n", image], check=True, stdout=subprocess.DEVNULL)
    expected = payload(NEW)
    if files(image) != {"SOURCE.BIN": expected, "COPY.BIN": expected}:
        raise ValueError("replacement file mismatch")


def expect_rejection(image, reason):
    try:
        check_replacement(image)
    except ValueError as error:
        if str(error) != reason:
            raise
    else:
        raise RuntimeError(f"missed {reason}")


def host_check():
    with media() as (old, new):
        if partial_copy(old):
            raise RuntimeError("untouched source counted as a copy")
        add(old, "COPY.BIN", payload(OLD)[:65536])
        if not partial_copy(old):
            raise RuntimeError("partial copy missed")
        add(old, "REST.BIN", payload(OLD)[65536:])
        if partial_copy(old):
            raise RuntimeError("complete payload counted as partial")
        expect_rejection(new, "replacement file mismatch")
        add(new, "COPY.BIN", payload(NEW))
        check_replacement(new)
        with new.open("r+b") as disk:
            disk.seek(-512, 2)
            disk.write(OLD)
        expect_rejection(new, "old data on replacement")
    if old.exists() or new.exists():
        raise RuntimeError("temporary media left behind")
    print("PASS synthetic partial copy, replacement and late sector detection")


if __name__ == "__main__":
    host_check()
