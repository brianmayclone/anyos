#!/usr/bin/env python3
"""Build a versioned catalog from reviewed, single-ID KDRV 2 PCI bundles."""
import argparse
from hashlib import sha256
from pathlib import Path
import re
import struct


def package(folder):
    raw = (folder / "Info.conf").read_bytes()
    if not 0 < len(raw) <= 16384:
        raise ValueError("invalid Info.conf length")
    fields = {}
    for line in raw.decode().splitlines():
        if line.strip() and not line.lstrip().startswith("#"):
            key, value = map(str.strip, line.split("=", 1))
            if key in fields or key == "match_class":
                raise ValueError("expected a single PCI ID")
            fields[key] = value
    if (fields["arch"] != "x86_64" or fields["schema"] != "2" or fields["abi"] not in ("2", "2.0")
            or not re.fullmatch(r"[a-fA-F0-9]{4}:[a-fA-F0-9]{4}", fields["match"])
            or not re.fullmatch(r"[a-zA-Z0-9_.-]+\.kdrv", fields["exec"]) or ".." in fields["exec"]):
        raise ValueError("unsupported driver manifest")
    image = (folder / fields["exec"]).read_bytes()
    if len(image) < 4096 or len(raw) + len(image) > (4 << 20) or image[:16] != struct.pack("<4sIII", b"KDRV", 2, 2, 0):
        raise ValueError("expected KDRV v2 ABI 2")
    return fields["match"].replace(":", "").lower(), raw, image


def pack(version, out, bundles):
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version):
        raise ValueError("invalid anyOS version")
    records = {}
    for folder in bundles:
        pci, info, image = package(folder)
        if pci in records:
            raise ValueError("duplicate PCI ID")
        records[pci] = (info + image, len(info))
    out.mkdir(parents=True)
    lines = ["anyOS-drivers-v1 x86_64 kdrv2", version]
    for pci, (payload, split) in sorted(records.items()):
        digest = sha256(payload).hexdigest()
        (out / f"anyos-x86_64.{digest}.ddv").write_bytes(payload)
        lines.append(f"{pci} {digest} {len(payload)} {split}")
    index = ("\n".join(lines) + "\n").encode()
    if len(index) > 1024 * 1024:
        raise ValueError("driver catalog exceeds 1 MiB")
    (out / "anyos-x86_64.drivers").write_bytes(index)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("version")
    cli.add_argument("output", type=Path)
    cli.add_argument("bundles", type=Path, nargs="*")
    args = cli.parse_args()
    pack(args.version, args.output, args.bundles)
