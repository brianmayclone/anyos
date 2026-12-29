#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""A release stops when its kernel no longer fits twice on the boot volume."""
from pathlib import Path
import re
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from pack_update import KERNEL_LIMIT, package


def pack(folder, size):
    kernel = folder / "krnl64"
    with kernel.open("wb") as file:
        file.truncate(size)
    package(folder / "sysroot", kernel, folder / "out", "0.0.1", manifest_only=True)


def main():
    sectors = re.search(r"ESP_SECTORS: u64 = (\d+) \* 2048;", (ROOT / "libs/libvolume/src/table/installer.rs").read_text())
    # File system, folders and boot loader take less than 512 KiB of it.
    room = int(sectors[1]) * 1024 * 1024 - 512 * 1024
    assert 2 * KERNEL_LIMIT + 64 * 1024 <= room, "two kernels do not fit on the boot volume"
    with tempfile.TemporaryDirectory() as work:
        folder = Path(work)
        for tree in ("Applications", "Libraries", "System"):
            (folder / "sysroot" / tree).mkdir(parents=True)
        pack(folder, KERNEL_LIMIT)
        try:
            pack(folder, KERNEL_LIMIT + 1)
        except ValueError as error:
            assert "updates only have room" in str(error), error
        else:
            raise AssertionError("a kernel that is too big was packed")
    print("update kernel size: ok")


if __name__ == "__main__":
    main()
