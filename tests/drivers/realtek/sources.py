# SPDX-License-Identifier: MIT
"""Check the per-file license choice and source hashes without a network."""
import hashlib
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[3]
DRIVER = ROOT / "third_party/rtw89"
# Two earlier anyOS changes are described in third_party/ORIGINS.md.
LOCAL = {
    "core.c": "17f5c1260c403fae46904cf715b6fcd0db85aad2ab3c2411648f03d713d7116d",
    "rtw8922a.c": "690fe3e081d09cc57532bca34fb6d68717ea0174e5e5c50e8463b883ab7ca05b",
}


def main():
    hashes = {}
    for line in (DRIVER / "linux-v6.12.sha256").read_text().splitlines():
        digest, name = line.split()
        if name in hashes or not re.fullmatch("[0-9a-f]{64}", digest):
            raise SystemExit(f"Invalid record for {name}")
        hashes[name] = digest
    files = {path.name for path in DRIVER.glob("*.[ch]")}
    if files != hashes.keys():
        raise SystemExit(f"Source inventory mismatch: {sorted(files ^ hashes.keys())}")
    for name in sorted(files):
        data = (DRIVER / name).read_bytes()
        if not re.fullmatch(rb"(//|/\*) SPDX-License-Identifier: GPL-2.0 OR BSD-3-Clause( \*/)?", data.splitlines()[0]):
            raise SystemExit(f"Review license of {name}")
        if hashlib.sha256(data).hexdigest() != LOCAL.get(name, hashes[name]):
            raise SystemExit(f"Review changes to {name}")
    print(f"rtw89: {len(files)} files under BSD-3-Clause, {len(LOCAL)} local adaptations")


if __name__ == "__main__":
    main()
