"""Join private WXE peak, filesystem and host disk records by guest uptime.

Host timestamps are sampling times near serial receipt. Busy time is for the
whole device. Neither overlapping guest phases nor concurrent calls add up
to elapsed installation time.
"""
import re

from windows_office_stage import counters

PEAK = {"02b9": 7, "02ba": 7, "0106": 2, "0003": 2, "position_us": 2}
FS = dict.fromkeys((
    "WRITE SLOT SETTLE VFS EXLOCK DETACH FINISH APPEND EXTEND OVERWRITE COMMIT "
    "ENTRY META GATE PASS SNAP DISK BARRIER DAEMON"
).split(), 3)


def records(lines, prefix, schema):
    result = {}
    pattern = re.compile(re.escape(prefix) + r" boot_ms=(\d+) (.*)")
    for line in lines:
        match = pattern.search(line)
        if not match:
            continue
        tick = int(match[1])
        fields = match[2].split()
        if tick in result or len(fields) != len(schema):
            raise ValueError(f"duplicate or incomplete {prefix} at {tick}")
        row = {}
        for (key, width), field in zip(schema.items(), fields):
            if not re.fullmatch(key + rf"=\d+(?:/\d+){{{width-1}}}", field):
                raise ValueError(f"invalid {prefix} field {key} at {tick}")
            row[key] = tuple(map(int, field.split("=")[1].split("/")))
        result[tick] = row
    return result


def disk_samples(lines):
    """Keep monotonic host milliseconds and Linux block stat field ten."""
    result = {}
    previous = None
    for line in lines:
        stamp, marker, *stats = line.split()
        if len(stats) < 11:
            raise ValueError("short block stat")
        sample = int(stamp), int(stats[9])
        if previous and (sample[0] <= previous[0] or sample[1] < previous[1]):
            raise ValueError("host clock or busy counter reset")
        previous = sample
        if marker == "-":
            continue
        if "," in marker or int(marker) in result:
            raise ValueError("ambiguous host marker")
        result[int(marker)] = sample
    return result


def joined(serial, disk):
    """Require one complete set per tick. Peaks reset even on a lost line."""
    lines = list(serial)
    marks = list(counters(lines))
    peaks = records(lines, "wxe peak_us_tid", PEAK)
    phases = records(lines, "fs io", FS)
    host = disk_samples(disk)
    ticks = [row[1] for row in marks]
    if len(ticks) < 2 or any(list(d) != ticks for d in (peaks, phases, host)):
        raise ValueError("unmatched or out-of-order samples")
    for a, b in zip(ticks, ticks[1:]):
        for table in (peaks, phases):
            for key, values in table[b].items():
                # Peak duration and TID reset. Only length bins accumulate.
                skip = 2 if key in PEAK and key != "position_us" else 0
                if any(x < y for x, y in zip(values[skip:], table[a][key][skip:])):
                    raise ValueError(f"counter reset for {key} at {b}")
    return marks, peaks, phases, host


def uncertain_intervals(ticks):
    """Report spans that could hide a whole WXE report.

    report_io emits at most once per 1000 guest ms, on service completion.
    A span of at least two periods can mean idle time or a missing report.
    Cumulative deltas still cover the span. Resettable peaks describe only
    the final reporting period, whose start is unknown in that case.
    """
    result = {}
    for previous, current in zip(ticks, ticks[1:]):
        elapsed = current - previous
        if elapsed < 1000:
            raise ValueError("guest reports closer than the minimum period")
        if elapsed >= 2000:
            result[current] = elapsed
    return result
