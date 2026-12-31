# SPDX-License-Identifier: MIT
"""Check the per-file license choice and source hashes without a network."""
import hashlib
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[3]
# The anyOS changes are described in third_party/ORIGINS.md.
LOCAL = {"rtw89": {
    "core.c": "17f5c1260c403fae46904cf715b6fcd0db85aad2ab3c2411648f03d713d7116d",
    "rtw8922a.c": "690fe3e081d09cc57532bca34fb6d68717ea0174e5e5c50e8463b883ab7ca05b",
}, "rtw88": {
    "pci.h": "8476223feba37bedfbfcfac07c6f0259a8322df6a8afbe997fab51a8eaba95d0",
    "pci.c": "dcd829c653b9818be4ce84160db9151a5d8f9551cee9d8d608210d630a0be1b7",
}}


def check(driver):
    folder = ROOT / "third_party" / driver
    local = LOCAL[driver]
    hashes = {}
    for line in (folder / "linux-v6.12.sha256").read_text().splitlines():
        digest, name = line.split()
        if name in hashes or not re.fullmatch("[0-9a-f]{64}", digest):
            raise SystemExit(f"Invalid record for {name}")
        hashes[name] = digest
    files = {path.name for path in folder.glob("*.[ch]")}
    if files != hashes.keys():
        raise SystemExit(f"Source inventory mismatch: {sorted(files ^ hashes.keys())}")
    for name in sorted(files):
        data = (folder / name).read_bytes()
        if not re.fullmatch(rb"(//|/\*) SPDX-License-Identifier: GPL-2.0 OR BSD-3-Clause( \*/)?", data.splitlines()[0]):
            raise SystemExit(f"Review license of {name}")
        if hashlib.sha256(data).hexdigest() != local.get(name, hashes[name]):
            raise SystemExit(f"Review changes to {name}")
    print(f"{driver}: {len(files)} files under BSD-3-Clause, {len(local)} local adaptations")


if __name__ == "__main__":
    for driver in LOCAL:
        check(driver)
