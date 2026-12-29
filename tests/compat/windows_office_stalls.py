"""Report intervals overlapping Office copy retries of at least 100 ms.

Run with verify.log, disk.txt and the UTF-16 service log. Each JSON line
describes one guest reporting interval. A retry spanning two intervals has
the same index in both. Peaks reset sequentially after the WXE sample.
The host device and filesystem counters include unrelated work.
"""
import argparse
import json
from pathlib import Path

from windows_office_blocks import retries
from windows_office_io import joined, uncertain_intervals
from windows_office_stage import align


def windows(serial, disk, service):
    marks, peaks, phases, host = joined(serial, disk)
    uncertain = uncertain_intervals([row[1] for row in marks])
    lines = list(service)
    align(marks, lines, announce=False)
    slow = []
    for index, (_, start, duration) in enumerate(retries(lines), 1):
        if duration < 100:
            continue
        if start < marks[0][0] or start + duration > marks[-1][0]:
            raise ValueError("slow retry outside guest coverage")
        slow.append((index, start, duration))

    for (utc, a, _), (end, b, _) in zip(marks, marks[1:]):
        overlaps = {index: min(end, t + ms) - max(utc, t)
                    for index, t, ms in slow if t < end and utc < t + ms}
        if not overlaps and b not in uncertain:
            continue
        yield {
            "boot_end_ms": b,
            "guest_span_ms": b - a,
            "retry_overlap_ms": overlaps,
            "host_span_ms": host[b][0] - host[a][0],
            "host_busy_ms": host[b][1] - host[a][1],
            "peak_us_tid": None if b in uncertain else {
                key: peaks[b][key][:2] for key in ("02b9", "02ba", "0106", "0003")
            },
            "fs_slow_completions": {
                key: row[2] - phases[a][key][2]
                for key, row in phases[b].items() if row[2] > phases[a][key][2]
            },
        }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("serial", "disk", "service"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    with (args.serial.open(errors="replace") as serial, args.disk.open() as disk,
          args.service.open(encoding="utf-16") as service):
        for row in windows(serial, disk, service):
            print(json.dumps(row))
