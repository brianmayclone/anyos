#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Name the kernel functions behind the last "wxe kernel samples" line.

Usage: kernel_samples.py LOG KERNEL.elf [ROWS]. The ELF file must belong to
the kernel that wrote the log.
"""
import bisect
import collections
import re
import subprocess
import sys

HIGHER_HALF = 0xFFFFFFFF80000000

def main():
    log, elf = sys.argv[1:3]
    rows = int(sys.argv[3]) if len(sys.argv) > 3 else 40
    with open(log, errors="replace") as file:
        found = [line for line in file if "wxe kernel samples:" in line]
    if not found:
        sys.exit("no kernel samples in this log")
    places = re.findall(r" ([0-9a-f]+)=(\d+)", found[-1].split("samples:")[1])
    names = subprocess.run(["nm", "-C", elf], capture_output=True, text=True, check=True).stdout
    symbols = sorted((int(p[0], 16), p[2]) for p in (l.split(" ", 2) for l in names.splitlines())
                     if len(p) == 3 and p[1] in "tTwW")
    starts = [s[0] for s in symbols]
    sums = collections.Counter()
    for place, count in places:
        # A place covers 64 bytes. Its middle names the function.
        at = bisect.bisect_right(starts, HIGHER_HALF + int(place, 16) + 32) - 1
        sums[symbols[at][1] if at >= 0 else "?"] += int(count)
    print("total", sum(sums.values()))
    for name, count in sums.most_common(rows):
        print(f"{count:7} {name[:150]}")

if __name__ == "__main__":
    main()
