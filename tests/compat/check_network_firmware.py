#!/usr/bin/env python3
"""Check WLAN files and network notices in the ISO and the actual update payload.

Run with the dist directory built from this checkout. Only the relevant byte
ranges of the uncompressed payload are read. The release signature is separate.
"""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
WIFI = "/System/Drivers/wifi/"


def expected_files(root):
    pins = {}
    network = root / "drivers/network"
    for group in ("wifi", "iwl_wifi/ucode", "iwl_wifi/pnvm", "wlan/firmware", "wlan/rtw88"):
        manifest = network / (group + ".sha256")
        for line in manifest.read_text().splitlines():
            digest, name = line.split()
            if WIFI + name in pins or Path(name).name != name:
                raise ValueError(f"Invalid or duplicate firmware name {name}")
            pins[WIFI + name] = digest
    rtl = root / "kernel/src/drivers/network/rtw89/firmware.sha256"
    pins[WIFI + "rtw8852b_fw-1.bin"] = rtl.read_text().strip()
    for driver in ("atheros", "realtek", "rtw88", "rtw89"):
        source = network if driver in ("atheros", "realtek") else root / "third_party"
        path = source / driver / "LICENSE"
        pins[f"/System/share/licenses/{driver}/LICENSE"] = hashlib.sha256(path.read_bytes()).hexdigest()
    return pins


def check(dist, pins):
    base = dist / "anyos-x86_64"
    entries = base.with_suffix(".manifest").read_text().splitlines()
    magic, arch, version, total = entries[0].split("\t")
    if magic != "ANYOS-1" or arch != "x86_64":
        raise ValueError("Unexpected update format")
    with tempfile.TemporaryDirectory() as work, base.with_suffix(".payload").open("rb") as payload:
        command = ["xorriso", "-osirrox", "on", "-indev", base.with_suffix(".iso")]
        targets = {}
        for index, name in enumerate(pins):
            targets[name] = Path(work) / str(index)
            command.extend(["-extract", name.upper(), targets[name]])
        command.extend(["-find", WIFI.upper().rstrip("/"), "-type", "f"])
        listing = subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True)
        expected = sorted(f"'{name.upper()}'" for name in pins if name.startswith(WIFI))
        if sorted(listing.stdout.splitlines()) != expected:
            raise ValueError("Unexpected WLAN file list in ISO")
        offset = 0
        seen = set()
        for row in entries[1:]:
            digest, size, name = row.split("\t")
            size = int(size)
            if size < 0 or (name.startswith(WIFI) and name not in pins):
                raise ValueError(f"Unexpected update entry {name}")
            if name in pins:
                data = targets[name].read_bytes()
                if len(data) != size or name in seen or hashlib.sha256(data).hexdigest() != pins[name]:
                    raise ValueError(f"Wrong ISO content, size or duplicate entry for {name}")
                payload.seek(offset)
                if pins[name] != digest or payload.read(size) != data:
                    raise ValueError(f"Update differs from the ISO for {name}")
                seen.add(name)
            offset += size
        if seen != pins.keys():
            raise ValueError(f"Missing from update {sorted(pins.keys() - seen)}")
        if offset != int(total) or offset != payload.seek(0, 2):
            raise ValueError("Wrong update length")
    print(f"PASS {version} ISO and update match all {len(pins)} network files")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dist", type=Path)
    check(parser.parse_args().dist, expected_files(ROOT))
