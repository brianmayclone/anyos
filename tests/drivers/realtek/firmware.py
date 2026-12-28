# SPDX-License-Identifier: MIT
"""Check the three rtw89 firmware bundles offline, before device access."""
import hashlib
from pathlib import Path
import struct
import sys

ROOT = Path(__file__).resolve().parents[3]
# The type comes from try_ce_fw in each chip's rtw89_chip_info. Firmware
# type 5 (NORMAL_CE) belongs to 8852B despite the adapter suffix.
BUNDLES = {
    "rtw8852b_fw-1.bin": (5, {1, 2}),
    "rtw8852c_fw-1.bin": (1, {0, 1, 2}),
    "rtw8922a_fw-1.bin": (1, {0, 1}),
}


def check(data, kind, cuts):
    # rtw89_mfw_hdr followed by fw_nr packed rtw89_mfw_info entries.
    if len(data) < 16 or data[0] != 0xff or len(data) < 16 + 16 * data[1]:
        raise ValueError("invalid multi-firmware header")
    found = set()
    end = 16 + 16 * data[1]
    for i in range(data[1]):
        cut, role, mp, start, size = struct.unpack_from("<BBBxII", data, 16 + 16 * i)
        if start < end or not size or start + size > len(data):
            raise ValueError(f"invalid firmware range at entry {i}")
        end = start + size
        if role == kind and not mp:
            if cut in found:
                raise ValueError(f"duplicate chip cut {cut}")
            found.add(cut)
    if found != cuts:
        raise ValueError(f"expected cuts {sorted(cuts)}, got {sorted(found)}")
    return ".".join(map(str, data[4:8]))


def main(directory):
    hashes = {"rtw8852b_fw-1.bin": (ROOT / "kernel/src/drivers/network/rtw89/firmware.sha256").read_text().strip(),
              "rtw8852c_fw-1.bin": "95e4226f7a4c2a506a5ea2bb8b6247842dd12fc312639750881c5bfdec7bbec5"}
    for row in (ROOT / "drivers/network/wlan/firmware.sha256").read_text().splitlines():
        digest, name = row.split()
        if name in hashes and hashes[name] != digest:
            raise ValueError(f"{name}: conflicting checksum")
        hashes[name] = digest
    for name, (kind, cuts) in BUNDLES.items():
        data = (directory / name).read_bytes()
        if hashlib.sha256(data).hexdigest() != hashes[name]:
            raise ValueError(f"{name}: checksum mismatch")
        version = check(data, kind, cuts)
        print(f"{name} {version}, type {kind}, cuts {sorted(cuts)}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: firmware.py DIRECTORY")
    main(Path(sys.argv[1]))
