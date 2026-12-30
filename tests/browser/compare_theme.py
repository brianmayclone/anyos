#!/usr/bin/env python3
"""Compare style time, ID rectangles and pixels in two offline surf-frame builds."""
import argparse
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

from top50 import run_once


def theme(count):
    values = "".join(f"--t{i:05d}:{i + 1}px;" for i in reversed(range(count)))
    return ("<!doctype html><style>body{" + values + "--t00000:47px} "
            "#t{background:teal;width:var(--t00000);height:var(--t00045)}</style><div id=t></div>")


def compare(binaries, folder, cycles, synthetic=False):
    expected = None
    samples = [[], []]
    for index in [1, 0, 0, 1] * cycles:
        stats, boxes, pixels = run_once(binaries[index], folder)
        frame = boxes, pixels.tobytes()
        if synthetic and boxes["t"][2:] != [47, 46]:
            raise ValueError(f"{folder.name} lost a declaration")
        if expected is not None and frame != expected:
            raise ValueError(f"{folder.name} changed pixels or ID rectangles")
        expected = frame
        samples[index].append(stats[3])
    print(folder.name, len(boxes), median(samples[0]), median(samples[1]), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("captures", type=Path, nargs="*", help="folders containing document.html")
    parser.add_argument("--cycles", type=int, default=8)
    args = parser.parse_args()
    if args.cycles < 1:
        parser.error("at least one cycle required")
    binaries = args.before.resolve(), args.after.resolve()
    print("sample IDs before_us after_us")
    with TemporaryDirectory() as work:
        for count in (256, 1024, 4096):
            folder = Path(work) / f"theme{count}"
            folder.mkdir()
            (folder / "document.html").write_text(theme(count))
            compare(binaries, folder, args.cycles, synthetic=True)
        for index, source in enumerate(args.captures):
            # Keep the replay's temporary raster and log away from the originals.
            folder = Path(work) / f"{index}-{source.resolve().name}"
            folder.mkdir()
            (folder / "document.html").write_bytes((source / "document.html").read_bytes())
            compare(binaries, folder, args.cycles)


if __name__ == "__main__":
    main()
