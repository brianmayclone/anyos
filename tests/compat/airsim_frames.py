#!/usr/bin/env python3
"""Measure a single AirSim Blocks UE4 run from LXE serial or WXE CSV output."""
import argparse
import csv
from datetime import datetime
import math
from pathlib import Path
import re

MARK = re.compile(r"\[([0-9.:-]+)\]\[ *(\d{1,3})\]Set new viewmode: Wireframe")


def camera_intervals(lines):
    """F1 starts with help hidden. Keep only closed-to-open pairs."""
    points = []
    for line in lines:
        match = MARK.search(line)
        if match:
            point = (datetime.strptime(match[1], "%Y.%m.%d-%H.%M.%S:%f"), int(match[2]))
            if not points or point != points[-1]:
                points.append(point)
    if len(points) < 3:
        raise ValueError("need at least three F1 events, starting with help hidden")
    for (start, first), (end, last) in zip(points[1::2], points[2::2]):
        elapsed = (end - start).total_seconds()
        frames = (last - first) % 1000
        if elapsed <= 0 or not frames:
            raise ValueError("ambiguous counter or timestamp, repeat with shorter intervals")
        yield frames, elapsed


def selected_adapter(lines):
    """Use the selected UE4 adapter. Boot capabilities also list unused renderers."""
    adapters = set()
    for line in lines:
        match = re.search(r"LogD3D11RHI:\s+Adapter Name:\s*(.+)", line)
        if match and match[1].strip():
            adapters.add(match[1].strip())
    if len(adapters) != 1:
        raise ValueError("need exactly one selected D3D11 adapter")
    return adapters.pop()


def capture(lines, warmup, expected=None):
    rows = csv.DictReader(lines)
    if 'FrameTime' not in (rows.fieldnames or []):
        raise ValueError("missing FrameTime column")
    times = []
    for row in rows:
        if row.get('FrameTime') == 'FrameTime':
            break  # UE appends column names before metadata
        value = float(row.get('FrameTime') or 'nan')
        if not math.isfinite(value) or value <= 0:
            raise ValueError("invalid frame time")
        times.append(value)
    if expected is not None and len(times) != expected:
        raise ValueError(f"expected {expected} frames, found {len(times)}")
    if not 0 <= warmup < len(times):
        raise ValueError("warmup leaves no samples")
    return len(times) - warmup, math.fsum(times[warmup:]) / 1000


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--warmup", type=int, default=0, help="frames to skip in a CSV")
    parser.add_argument("--expected-frames", type=int, help="require this many CSV frames before warmup")
    parser.add_argument("--render-log", type=Path, help="matching WXE serial log for the selected D3D11 adapter")
    args = parser.parse_args()
    with args.path.open(encoding="utf-8-sig", errors="replace", newline="") as src:
        try:
            if args.path.suffix.lower() == ".csv":
                samples = [capture(src, args.warmup, args.expected_frames)]
                if args.render_log:
                    with args.render_log.open(encoding="utf-8", errors="replace") as log:
                        print(f"D3D11 adapter={selected_adapter(log)}")
            else:
                if args.warmup or args.expected_frames is not None or args.render_log:
                    parser.error("capture options only apply to CSV")
                print("Assumes every F1 event was logged and each interval spans <1000 frames.")
                samples = list(camera_intervals(src))
        except ValueError as exc:
            parser.error(str(exc))
    count = sum(n for n, _ in samples)
    seconds = sum(t for _, t in samples)
    print(f"intervals={len(samples)}, {count} frames, {seconds:.3f} s, {count/seconds:.2f} FPS")


if __name__ == "__main__":
    main()
