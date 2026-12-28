#!/usr/bin/env python3
"""NVIDIA's signed firmware for tests on a real card, unchanged from linux-firmware.

    python3 tests/lab/nvidia_firmware.py --chip gp104 DIRECTORY

Prints one SOURCE=TARGET for each file, as --file of tests/lab/graphics.py takes
them. The driver only loads the files into memory. They are neither in the
repository nor in an image for users. LICENCE.nvidia lies beside them.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from pathlib import Path
import urllib.request

RELEASE = "https://gitlab.com/kernel-firmware/linux-firmware/-/raw/20250917/"
MANIFEST = Path(__file__).resolve().with_suffix(".sha256")  # checksum, place there, name for the driver


def fetch(folder, checksum, place, name):
    target = folder / name
    data = target.read_bytes() if target.is_file() else b""
    if hashlib.sha256(data).hexdigest() != checksum:
        with urllib.request.urlopen(RELEASE + place, timeout=60) as answer:
            data = answer.read()
        if hashlib.sha256(data).hexdigest() != checksum:
            raise SystemExit(f"{place} is not the expected file")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    return f"{target}=System/Drivers/firmware/{name}"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    lines = [line.split() for line in MANIFEST.read_text().splitlines()]
    chips = sorted({name.split("/")[1] for _, _, name in lines if name.count("/") > 1})
    parser.add_argument("--chip", choices=chips, required=True)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    wanted = [line for line in lines if line[2].split("/")[1] in (args.chip, "LICENCE.nvidia")]
    with ThreadPoolExecutor(8) as pool:
        print("\n".join(pool.map(lambda line: fetch(args.directory.resolve(), *line), wanted)))


if __name__ == "__main__":
    main()
