"""Check an initially empty destination on a stopped anyOS guest overlay.

Pass the original fixture directory on the host, source and destination
directories in the guest, and the basenames copied by a drag or paste.
Omit all basenames to check cancellation. Only use disposable directories.
"""
import argparse
from hashlib import sha256
from pathlib import Path

import guest_files


def verify(disk, fixtures, source, target, selected):
    # Match the exFAT reader's path lookup, including case folding.
    if source.strip("/").casefold() == target.strip("/").casefold():
        raise ValueError("source and target must be different directories")
    if not fixtures or not set(selected) <= fixtures.keys() or len(set(selected)) != len(selected):
        raise ValueError("expected unique names from the fixture set")
    paths = []
    for folder, expected in ((source, fixtures), (target, selected)):
        actual = guest_files.names(disk, folder)
        if actual is None or sorted(actual) != sorted(expected):
            raise ValueError(f"{folder} expected {sorted(expected)!r}, found {actual!r}")
        paths.extend(f"{folder}/{name}" for name in expected)
    files = guest_files.read(disk, paths)
    info = guest_files.metadata(disk, paths)
    for path in paths:
        name = path.rsplit("/", 1)[1]
        entry = info[path]
        if not entry or entry.name != name or files.get(path) != fixtures[name]:
            raise ValueError(f"unexpected name or bytes at {path}")
        print(path, sha256(files[path]).hexdigest(), entry)
        # Native exFAT treats zero permission bits as full access.
        original = info[f"{source}/{name}"]
        if (entry.mode or 0xfff) != (original.mode or 0xfff):
            raise ValueError(f"mode changed at {path} from {original.mode:#x} to {entry.mode:#x}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("disk", type=Path)
    cli.add_argument("fixtures", type=Path)
    cli.add_argument("source")
    cli.add_argument("target")
    cli.add_argument("selected", nargs="*")
    args = cli.parse_args()
    files = {f.name: f.read_bytes() for f in args.fixtures.iterdir() if f.is_file()}
    verify(args.disk, files, args.source, args.target, args.selected)
