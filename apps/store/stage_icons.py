#!/usr/bin/env python3
"""Optionally seed a release image with verified Debian AppStream icons."""
import argparse
import hashlib
from pathlib import Path
import tempfile
import urllib.request

SOURCE = "https://deb.debian.org/debian/dists/bookworm/main/dep11"
DIGESTS = {
    64: "7c4f3b5d1dc6a49c10df54032c4f640cca1906ea6fbcadedbd52b8a9eb540390",
    128: "22f0511f48584b20eeb1442da2f0e436baeace5648b6fb13a2285e1110a27957",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sysroot", type=Path)
    parser.add_argument("--archives", type=Path, help="Folder with icons-64x64.tar.gz and icons-128x128.tar.gz")
    args = parser.parse_args()
    folder = args.sysroot / "System/etc/apkg"
    folder.mkdir(parents=True, exist_ok=True)
    for size, digest in DIGESTS.items():
        name = f"icons-{size}x{size}.tar.gz"
        with (args.archives / name).open("rb") if args.archives else urllib.request.urlopen(f"{SOURCE}/{name}", timeout=60) as source:
            data = source.read(16 * 1024 * 1024)
        if hashlib.sha256(data).hexdigest() != digest:
            raise SystemExit(f"Unexpected SHA-256 of {name}")
        with tempfile.NamedTemporaryFile(dir=folder, delete=False) as output:
            output.write(data)
        temporary = Path(output.name)
        temporary.chmod(0o644)
        temporary.replace(folder / f"dep11-bookworm-{size}.tar.gz")


if __name__ == "__main__":
    main()
