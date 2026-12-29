"""Private WXE timing experiment. Correlate offline setup groups with guest counters.

Usage: python3 windows_office_stage.py verify.log service.log
Only report aggregate numbers. Durations span entry to return, including
preemption and waits. Different services can overlap on multiple threads.
"""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re

LABELS = {
    "02b9": "ReadFile", "02ba": "WriteFile", "0106": "CreateFileW",
    "0003": "NtClose", "0292": "attributes", "02d7": "settime",
    "02a8": "move", "0336": "hive", "0004": "NtReadFile", "0005": "NtWriteFile",
    "026e": "map", "026f": "unmap", "02d3": "hardlink",
}


def groups(lines):
    """Use the embedded end timestamp, not the later log flush time."""
    for line in lines:
        fields = line.split("\t")
        if len(fields) != 9 or fields[5] != "6la6o" or "CDownloadManager.ProcessGroup" not in fields[7]:
            continue
        envelope = json.loads(fields[7].split(" ", 1)[1])
        message = json.loads(json.loads(envelope["ContextData"])["message"])
        if message.get("function") != "CDownloadManager.ProcessGroup":
            continue
        stamp = datetime.fromisoformat(message["time"])
        if stamp.tzinfo is None:
            stamp = stamp.replace(tzinfo=timezone.utc)
        stop = round(stamp.timestamp() * 1000)
        duration = re.fullmatch(r"(\d+)h:(\d+)m:(\d+)s:(\d+)ms:(\d+)us", message["duration"])
        if not duration:
            raise ValueError("unexpected group duration")
        h, m, s, ms, us = map(int, duration.groups())
        elapsed = ((h * 60 + m) * 60 + s) * 1000 + ms + us / 1000
        yield message["count"]["tasks"], stop - elapsed, stop


def counters(lines):
    """Discard truncated records. Reject clock changes and counter resets."""
    previous = None
    for line in lines:
        match = re.search(r"wxe io utc_ms=(\d+) boot_ms=(\d+) (.+)", line)
        if not match:
            continue
        stamp, boot = int(match[1]), int(match[2])
        fields = match[3].split()
        if len(fields) != len(LABELS):
            continue
        values = {}
        for key, field in zip(LABELS, fields):
            item = re.fullmatch(key + r"=(\d+)/(\d+)", field)
            if not item:
                break
            values[key] = int(item[1]), int(item[2])
        if len(values) != len(LABELS):
            continue
        if previous:
            old, old_boot, baseline = previous
            if stamp <= old or boot <= old_boot or abs((stamp - old) - (boot - old_boot)) > 20:
                raise ValueError("guest clock changed")
            if any(x < y for k in values for x, y in zip(values[k], baseline[k])):
                raise ValueError("service counter went backwards")
        previous = stamp, boot, values
        yield previous


def align(snapshots, lines, *, announce=True):
    """Check the two clocks against the first logged unsupported hard link."""
    for line in lines:
        fields = line.split("\t")
        if len(fields) != 9 or fields[5] != "8b889" or "create_hard_link:" not in line:
            continue
        dt = datetime.strptime(fields[0], "%m/%d/%Y %H:%M:%S.%f")
        mark = round(dt.replace(tzinfo=timezone.utc).timestamp() * 1000)
        for previous, current in zip(snapshots, snapshots[1:]):
            if previous[0] <= mark <= current[0] and current[2]["02d3"][1] > previous[2]["02d3"][1]:
                if announce:
                    print(f"hard link marker {mark} bracketed by {previous[0]}..{current[0]}")
                return
        raise ValueError("hard link marker does not coincide with a service count increase")
    raise ValueError("no hard link marker for clock alignment")


def report(snapshots, tasks, start, end):
    inside = [row for row in snapshots if start <= row[0] <= end]
    if len(inside) < 2:
        raise ValueError("insufficient coverage")
    a, _, first = inside[0]
    b, _, last = inside[-1]
    gap = max(y[0] - x[0] for x, y in zip(inside, inside[1:]))
    print(f"{tasks} tasks, UTC ms {start:.3f}..{end}, duration {end-start:.3f} ms")
    print(f"covered {a}..{b} ({b-a} ms), {len(inside)} snapshots, largest gap {gap} ms")
    for key, label in LABELS.items():
        ms = last[key][0] - first[key][0]
        n = last[key][1] - first[key][1]
        print(f"{key} {label} {ms} ms {n} calls")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", type=Path)
    parser.add_argument("service", type=Path)
    args = parser.parse_args()
    snapshots = list(counters(args.serial.read_text(errors="replace").splitlines()))
    lines = args.service.read_text(encoding="utf-16").splitlines()
    align(snapshots, lines)
    spans = list(groups(lines))
    if not spans:
        raise SystemExit("no group records")
    for span in spans:
        report(snapshots, *span)
