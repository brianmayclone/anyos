#!/usr/bin/env python3
"""Compare ARM64 translators with native code on one fixed benchmark.

compare.py WORK NAME=COMMAND...   e.g. qemu=/usr/bin/qemu-aarch64 dynarmic=./dynrun
Prints the best time of five runs. A different result is an error.
"""
import math
from pathlib import Path
import shlex
import subprocess
import sys

work, source = Path(sys.argv[1]), Path(__file__).with_name("bench.c")
flags = ("-O2 -ffreestanding -fno-stack-protector -fno-builtin -fno-math-errno "
         "-nostdlib -static -fuse-ld=lld -fno-pic -ffp-contract=off").split()
subprocess.run(["clang", *flags, source, "-o", work / "bench.x64"], check=True)
subprocess.run(["clang", "--target=aarch64-linux-gnu", *flags, source, "-o", work / "bench.a64"], check=True)
runs = {"native": [work / "bench.x64"]}
for arg in sys.argv[2:]:
    name, command = arg.split("=", 1)
    runs[name] = [*shlex.split(command), work / "bench.a64"]
best, results = {}, {}
for _ in range(5):
    for name, command in runs.items():
        out = subprocess.run(command, check=True, capture_output=True, text=True, timeout=120).stdout
        for line in out.splitlines():
            test, time, _, result = line.split()
            if results.setdefault(test, result) != result:
                sys.exit(f"{name}: wrong result in {test}")
            best[test, name] = min(best.get((test, name), 1 << 60), int(time))
print("| Test | native (ms) | " + " | ".join(list(runs)[1:]) + " |\n|---|---:|" + "---:|" * (len(runs) - 1))
for test in results:
    native = best[test, "native"]
    print(f"| {test} | {native / 1000:.0f} | " + " | ".join(f"{best[test, n] / native:.1f}x" for n in list(runs)[1:]) + " |")
for name in list(runs)[1:]:
    ratios = [best[t, name] / best[t, "native"] for t in results if t != "atomic"]
    print(f"{name}: {math.prod(ratios) ** (1 / len(ratios)):.1f}x without atomic", file=sys.stderr)
