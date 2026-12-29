#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Name the kernel functions behind the last "wxe kernel samples" line.

Usage: kernel_samples.py LOG KERNEL.elf [ROWS]. The ELF file must belong to
the kernel that wrote the log. Add --between START END for two exact
kernel sample timestamps in guest ms. Compare only places visible throughout.
Name and page directory cannot exclude silent reuse by the same executable.
Timer hits are samples, not elapsed time.
"""
import argparse
import bisect
import collections
import re
import subprocess
import sys

HIGHER_HALF = 0xFFFFFFFF80000000


def interval(lines, start, end):
    """Reject visible owner changes, resets and ambiguous top-list entries."""
    if start >= end:
        raise ValueError("expected increasing timestamps")
    previous = ""
    owner = first = last = None
    shared = set()
    for line in lines:
        header = previous
        previous = line
        if "wxe kernel samples:" not in line:
            continue
        row = re.fullmatch(r"\[(\d+)\] wxe kernel samples: (0x[0-9a-f]+) (.+)", line.strip())
        if row is None:
            if last and last[0] < end:
                raise ValueError("damaged kernel sample")
            continue
        tick = int(row[1])
        if not start <= tick <= end:
            continue
        info = re.fullmatch(r"\[(\d+)\] wxe samples: (.+) (0x[0-9a-f]+) total=(\d+)(?: .*)?",
                            header.strip())
        if not info or info[3] != row[2] or int(info[1]) > tick:
            raise ValueError("missing matching process header")
        if owner and owner != (info[2], info[3]):
            raise ValueError("sample owner changed")
        owner = info[2], info[3]
        counts = {}
        duplicates = set()
        for field in row[3].split():
            pair = re.fullmatch(r"([0-9a-f]+)=(\d+)", field)
            if not pair or int(pair[1], 16) % 64:
                raise ValueError("invalid kernel place")
            if pair[1] in counts:
                duplicates.add(pair[1])
            counts[pair[1]] = int(pair[2])
        # A cleared hash slot can split one bin across two entries. The
        # top-400 cutoff can hide one of them, so exclude known splits.
        for key in duplicates:
            del counts[key]
        if last:
            if tick <= last[0] or int(info[4]) < last[1]:
                raise ValueError("timestamp or sample total reset")
            shared.intersection_update(counts)
            if any(counts[k] < last[2][k] for k in shared):
                raise ValueError("kernel place reset")
        else:
            first = tick, counts
            shared = set(counts)
        last = tick, int(info[4]), counts
    if not first or first[0] != start or last[0] != end or not shared:
        raise ValueError("missing endpoint or no continuously visible places")
    return owner, [(k, last[2][k] - n) for k, n in first[1].items() if k in shared]


def interval_symbols(places, lines):
    """Attribute only whole 64-byte bins with one covering text symbol."""
    bins = {HIGHER_HALF + int(k, 16): v for k, v in places if v}
    starts = sorted(bins)
    labels = collections.defaultdict(list)
    for line in lines:
        fields = line.split(maxsplit=3)
        if len(fields) != 4 or fields[2] not in ("t", "T", "w", "W"):
            continue
        base, length = (int(value, 16) for value in fields[:2])
        i = bisect.bisect_left(starts, base - 63)
        while length and i < len(starts) and starts[i] < base + length:
            at = starts[i]
            full = base <= at and at + 64 <= base + length
            labels[at].append(fields[3] if full else "?")
            i += 1
    sums = collections.Counter()
    for at, count in bins.items():
        name = labels[at][0] if len(labels[at]) == 1 else "?"
        sums[name] += count
    return sums


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log")
    parser.add_argument("elf")
    parser.add_argument("rows", type=int, nargs="?", default=40)
    parser.add_argument("--between", type=int, nargs=2, metavar=("START", "END"))
    args = parser.parse_args()
    with open(args.log, errors="replace") as file:
        if args.between:
            try:
                owner, places = interval(file, *args.between)
            except ValueError as exc:
                parser.error(str(exc))
            print(*owner, "continuously visible places", len(places))
        else:
            found = [line for line in file if "wxe kernel samples:" in line]
            if not found:
                sys.exit("no kernel samples in this log")
            places = re.findall(r" ([0-9a-f]+)=(\d+)", found[-1].split("samples:")[1])
    if args.between:
        names = subprocess.run(["nm", "-nCS", args.elf], capture_output=True,
                               text=True, check=True).stdout
        sums = interval_symbols(places, names.splitlines())
        print("samples at continuously visible places", sum(sums.values()))
        for name, count in sums.most_common(args.rows):
            print(f"{count:7} {name[:150]}")
        return
    names = subprocess.run(["nm", "-C", args.elf], capture_output=True, text=True, check=True).stdout
    symbols = sorted((int(p[0], 16), p[2]) for p in (l.split(" ", 2) for l in names.splitlines())
                     if len(p) == 3 and p[1] in "tTwW")
    starts = [s[0] for s in symbols]
    sums = collections.Counter()
    for place, count in places:
        # A place covers 64 bytes. Its middle names the function.
        at = bisect.bisect_right(starts, HIGHER_HALF + int(place, 16) + 32) - 1
        sums[symbols[at][1] if at >= 0 else "?"] += int(count)
    print("total", sum(sums.values()))
    for name, count in sums.most_common(args.rows):
        print(f"{count:7} {name[:150]}")

if __name__ == "__main__":
    main()
