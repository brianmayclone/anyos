#!/usr/bin/env python3
"""Check that every Cargo.lock in use matches its Cargo.toml.

The build uses --locked in places, so an outdated file stops it on a fresh
checkout, while a folder that was built before may not notice. Nothing is
compiled and no file is changed. To correct a file that is reported, run
`cargo metadata --format-version 1 >/dev/null` in its folder and commit it.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
# Not part of any build.
SKIPPED = {
    "libs/libcorefs-tools_tests/Cargo.lock",  # CoreFS is not developed further
    "tools/mkfs-corefs-host/Cargo.lock",
    "libs/uisys_client/Cargo.lock",  # old library outside of the workspace
}


def cargo(folder, *args):
    return subprocess.run(["cargo", *args], cwd=folder, text=True,
                          stdin=subprocess.DEVNULL, capture_output=True)


def check(lock):
    """None for a file that no build uses, otherwise the error or an empty text."""
    folder = (ROOT / lock).parent
    if lock in SKIPPED or not (folder / "Cargo.toml").is_file():
        return None
    found = cargo(folder, "locate-project", "--workspace", "--message-format", "plain")
    if found.returncode:
        return found.stderr.strip()
    # Members of a workspace use the file of the workspace.
    if Path(found.stdout.strip()).parent != folder:
        return None
    result = cargo(folder, "metadata", "--locked", "--format-version", "1")
    return result.stderr.strip() if result.returncode else ""


def main():
    listed = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "Cargo.lock", "*/Cargo.lock"], cwd=ROOT, text=True)
    locks = [name for name in listed.split("\0") if name]
    with ThreadPoolExecutor(4) as pool:
        results = dict(zip(locks, pool.map(check, locks)))
    used = {name: error for name, error in results.items() if error is not None}
    failed = {name: error for name, error in used.items() if error}
    for name, error in failed.items():
        print(f"FAIL {name}\n  " + error.replace("\n", "\n  "))
    print(f"{len(used)} lock files in use, {len(failed)} do not match, "
          f"{len(locks) - len(used)} not used")
    if not used:
        sys.exit("no lock file found")
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())
