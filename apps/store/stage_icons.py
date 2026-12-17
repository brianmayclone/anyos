#!/usr/bin/env python3
"""Optionally seed a release image with verified Debian AppStream icons."""
import argparse
import hashlib
from pathlib import Path
import tempfile
import urllib.request

URL = "https://deb.debian.org/debian/dists/bookworm/main/dep11/icons-64x64.tar.gz"
DIGEST = "7c4f3b5d1dc6a49c10df54032c4f640cca1906ea6fbcadedbd52b8a9eb540390"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sysroot", type=Path)
    parser.add_argument("--archive", type=Path, help="Local icons-64x64.tar.gz for an offline build")
    args = parser.parse_args()
    path = args.sysroot / "System/etc/apkg/dep11-bookworm-64.tar.gz"
    path.parent.mkdir(parents=True, exist_ok=True)
    with args.archive.open("rb") if args.archive else urllib.request.urlopen(URL, timeout=60) as source:
        data = source.read(8 * 1024 * 1024)
    if hashlib.sha256(data).hexdigest() != DIGEST:
        raise SystemExit("Unexpected Debian icon archive SHA-256")
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as output:
        output.write(data)
    temporary = Path(output.name)
    temporary.chmod(0o644)
    temporary.replace(path)


if __name__ == "__main__":
    main()
