"""Estimate full-transfer copy loop counts using two separate package traces.

Only the last observed commit per source in each verbose guest is used.
Matching relative names and lengths do not establish file identity, actual
copy API, block size, partial transfers, or time saved. Never print paths.
"""
import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re

SOURCE = re.compile(r"PackageFiles/([0-9a-fA-F-]{36})/(.+)")
COMMIT = re.compile(r"^\[\d+\] \[exfat-commit\] path=.*/Microsoft Office/Updates/Download/"
                    r"(PackageFiles/.+) size=(\d+) entry_dirty=true durable=(?:true|false)$")


def sizes(lines):
    last = {}
    for line in lines:
        match = COMMIT.fullmatch(line.rstrip())
        if match and (source := SOURCE.fullmatch(match[1])):
            last[source.groups()] = int(match[2])
    lengths = {}
    for (_, name), size in last.items():
        lengths.setdefault(name, set()).add(size)
    return {name: next(iter(values)) for name, values in lengths.items() if len(values) == 1}


def retries(lines):
    """Match adjacent retry events on one thread. Success carries no path."""
    pending = thread = None
    seen = set()
    for line in lines:
        row = line.split("\t")
        if len(row) != 9 or row[5] not in ("8b889", "6c4fb"):
            continue
        if thread is None:
            thread = row[1:3]
        if thread != row[1:3]:
            raise ValueError("multiple event threads")
        stamp = datetime.strptime(row[0], "%m/%d/%Y %H:%M:%S.%f")
        if row[5] == "8b889":
            message = json.loads(row[7][row[7].index("{"):])["ErrorMessage"]
            if "create_hard_link: The request is not supported." not in message:
                raise ValueError("unexpected link failure")
            src, dst = re.findall(r'"([^"]+)"', message.replace(chr(92), "/"))
            source = SOURCE.fullmatch(src.partition("/Microsoft Office/Updates/Download/")[2])
            if not source or source[2] != dst.partition("/Microsoft Office/")[2]:
                raise ValueError("source and destination differ")
            if source[2] in seen:
                raise ValueError("repeated source")
            seen.add(source[2])
            pending = source[2], stamp
        else:
            if not pending or "Succeeded with copy retry." not in row[7] or stamp < pending[1]:
                raise ValueError("invalid retry")
            start = round(pending[1].replace(tzinfo=timezone.utc).timestamp() * 1000)
            yield pending[0], start, round((stamp - pending[1]).total_seconds() * 1000)
            pending = None


def delays(lines):
    for name, _, ms in retries(lines):
        yield name, ms


def report(events, first, second):
    buckets = {key: [] for key in ("unknown", "<=64KiB", "64..128KiB", ">128KiB")}
    for name, ms in events:
        n = first.get(name)
        if n is None or n != second.get(name):
            buckets["unknown"].append((0, ms))
        else:
            key = "<=64KiB" if n <= 65536 else "64..128KiB" if n <= 131072 else ">128KiB"
            buckets[key].append((n, ms))
    print("bucket pairs ms slow_count slow_ms modeled_64KiB modeled_128KiB")
    for key, pairs in buckets.items():
        slow = [ms for _, ms in pairs if ms >= 100]
        blocks = [sum((n + k - 1) // k for n, _ in pairs) for k in (65536, 131072)]
        print(key, len(pairs), sum(ms for _, ms in pairs), len(slow), sum(slow),
              *(blocks if key != "unknown" else ["-", "-"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("service", type=Path)
    parser.add_argument("serial", type=Path, nargs=2)
    args = parser.parse_args()
    traces = []
    for path in args.serial:
        with path.open(errors="replace") as stream:
            traces.append(sizes(stream))
    with args.service.open(encoding="utf-16") as stream:
        report(delays(stream), *traces)
