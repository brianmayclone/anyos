#!/usr/bin/env python3
"""Put Intel's power saving firmware for i915.mod into a system root.

    scripts/stage_i915_firmware.py SYSROOT STAMP
    scripts/stage_i915_firmware.py --remove SYSROOT STAMP

The files come unchanged from linux-firmware, drivers/gpu/intel/linux/firmware.sha256
names each. Without a network the image stays without them, and the driver
works with less power saving: a warning, status 0 and no STAMP, so the next
build tries again. A file with another checksum is an error.
"""
import argparse
import hashlib
import http.client
from pathlib import Path
import shutil
import sys
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "drivers/gpu/intel/linux/firmware.sha256"
RELEASE = "20250917"
COMMIT = "add225168d0d1ba4c174d5eb15272b53de01ad5a"
MIRRORS = [f"https://gitlab.com/kernel-firmware/linux-firmware/-/raw/{COMMIT}/%s",
           f"https://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git/plain/%s?id={COMMIT}"]
LICENCE = "LICENSE.i915"


def fetch(name, wanted):
    for mirror in MIRRORS:
        try:
            with urllib.request.urlopen(mirror % name, timeout=30) as answer:
                data = answer.read()
        except (OSError, http.client.HTTPException) as why:
            print(f"No {name} from {mirror.split('/')[2]}: {why}", file=sys.stderr)
            continue
        if hashlib.sha256(data).hexdigest() != wanted:
            sys.exit(f"{name} from {mirror.split('/')[2]} does not match {MANIFEST.name}")
        return data
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--remove", action="store_true")
    parser.add_argument("sysroot", type=Path)
    parser.add_argument("stamp", type=Path, nargs="?")
    args = parser.parse_args()
    target = args.sysroot / "System/Drivers/firmware/i915"
    overview = args.sysroot / "System/share/licenses/i915-firmware"
    for folder in (target, overview):
        shutil.rmtree(folder, ignore_errors=True)
    if args.stamp:
        args.stamp.unlink(missing_ok=True)
    if args.remove:
        return
    rows = [line.split() for line in MANIFEST.read_text().splitlines()]
    files = {name: fetch(name, wanted) for wanted, name in rows}
    if None in files.values():
        print("WARNING: The image will not contain Intel's power saving firmware for i915", file=sys.stderr)
        return
    target.mkdir(parents=True)
    overview.mkdir(parents=True)
    for name, data in files.items():
        (target / Path(name).name).write_bytes(data)
    (overview / LICENCE).write_bytes(files[LICENCE])
    (target / "ORIGIN.txt").write_text(
        f"Unchanged from linux-firmware {RELEASE}, commit {COMMIT}\n"
        "https://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git\n\n"
        "SHA-256:\n" + "".join(f"{wanted}  {name}\n" for wanted, name in rows))
    if args.stamp:
        args.stamp.touch()


if __name__ == "__main__":
    main()
