#!/usr/bin/env python3
"""Check that every icon in apps/store/vendor-icons.tsv is still the listed one.

Run it before a release. With --write, a changed picture gets its new size and
SHA-256. Look at the picture first.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from pathlib import Path
import sys
import urllib.request

LIST = Path(__file__).resolve().parents[2] / "apps/store/vendor-icons.tsv"
LIMIT = 1024 * 1024


def load(url):
    request = urllib.request.Request(url, headers={"User-Agent": "Wget/1.0 (anyOS)", "Accept": "*/*"})
    try:
        with urllib.request.urlopen(request, timeout=20) as answer:
            data = answer.read(LIMIT + 1)
    except OSError as error:
        return None, str(error)
    if len(data) > LIMIT or not data.startswith((b"\x89PNG\r\n\x1a\n", b"\xff\xd8\xff", b"\0\0\x01\0", b"RIFF")):
        return None, "not a picture of the allowed size"
    return data, ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="Take over changed pictures")
    args = parser.parse_args()
    lines = LIST.read_text(encoding="utf-8").splitlines()
    rows = [line.split("\t") for line in lines if not line.startswith("#")]
    with ThreadPoolExecutor(8) as pool:
        results = list(pool.map(lambda row: load(row[3]), rows))
    failed = 0
    for row, (data, error) in zip(rows, results):
        if data is None:
            print(f"UNAVAILABLE {row[0]}: {error}")
            failed += 1
            continue
        size, digest = str(len(data)), hashlib.sha256(data).hexdigest()
        if [size, digest] != row[1:3]:
            print(f"CHANGED {row[0]}: {row[3]}")
            failed += not args.write
            row[1:3] = size, digest
    if args.write:
        head = [line for line in lines if line.startswith("#")]
        LIST.write_text("\n".join(head + ["\t".join(row) for row in rows]) + "\n", encoding="utf-8")
    print(f"{len(rows) - failed} of {len(rows)} icons are as listed")
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())
