"""Check one fs2789 command per guest and summarize alternating pairs.

Pass accepted serial logs in chronological order, e.g.
python3 tests/compat/fs2789.py read A/a1.log B/b1.log B/b2.log A/a2.log A/a3.log B/b3.log
Use the side as the parent directory name. Check build, disk, host conditions
and workload hashes separately as described in docs/performance.md. Record
failed attempts separately and repeat the entire pair in the same order.
"""
import argparse
from hashlib import sha256
from pathlib import Path
import re
from statistics import median

from run import guest_diagnostics


BLOCK = {"read": 65536, "write": 65536, "small": 4096}
SPAWN = rb"spawn: '/System/var/lxe/rootfs/opt/fs2789' -> T"


def elapsed_ns(log, mode):
    """Return one verified interval, rejecting ambiguous process boundaries."""
    if mode not in BLOCK:
        raise ValueError("unknown workload")
    errors = guest_diagnostics(log)
    errors.extend(msg for msg in (b"NVMe: no interrupts for queue", b"NVMe: no answer",
                                  b"NVMe: I/O error", b"NVMe: a request failed") if msg in log)
    if errors:
        raise ValueError(f"guest diagnostics {errors}")
    start = re.search(SPAWN + rb"([1-9][0-9]*) ", log)
    if not start or log.count(SPAWN) != 1 or log.count(b"FS2789") != 2:
        raise ValueError("expected one launch and two markers")
    begin = f"FS2789 BEGIN {mode} n=1024 block={BLOCK[mode]}".encode()
    end = f"FS2789 END {mode} ".encode()
    first = re.search(rb"^" + begin + rb"\r?$", log, re.M)
    last = re.search(rb"^" + end + rb"start_ns=(\d+) end_ns=(\d+) elapsed_ns=(\d+) PASS\r?$", log, re.M)
    exit_tid = b"lxe exit: tid=" + start[1] + b" "
    done = re.search(exit_tid + rb"parent=\d+ code=0 ", log)
    if not (first and last and done and log.count(exit_tid) == 1
            and start.end() <= first.start() < last.start() < done.start()):
        raise ValueError("incomplete or out-of-order workload")
    a, b, duration = map(int, last.groups())
    if not 0 < duration == b - a:
        raise ValueError("invalid clock interval")
    return duration


def pairs(mode, runs):
    """In both units a positive change means an improvement over A."""
    if mode not in BLOCK or len(runs) < 6 or len(runs) % 2:
        raise ValueError("need a known mode and at least three complete pairs")
    values = []
    for i, (side, ns) in enumerate(runs):
        if side != "ABBA"[i % 4] or type(ns) is not int or ns <= 0:
            raise ValueError(f"invalid order or interval at run {i + 1}")
        values.append(ns / 1e6 if mode == "small" else 64e9 / ns)
    result = []
    for i in range(0, len(values), 2):
        a, b = values[i:i + 2]
        if i % 4:
            a, b = b, a
        delta = a - b if mode == "small" else b - a
        result.append((a, b, 100 * delta / a))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=BLOCK)
    parser.add_argument("logs", nargs="+", type=Path)
    args = parser.parse_args()
    runs = []
    seen = set()
    for path in args.logs:
        try:
            log = path.read_bytes()
            key = sha256(log).digest()
            if key in seen:
                raise ValueError("repeated log file")
            seen.add(key)
            runs.append((path.parent.name, elapsed_ns(log, args.mode)))
        except (OSError, ValueError) as error:
            parser.error(f"{path} {error}")
    try:
        rows = pairs(args.mode, runs)
    except ValueError as error:
        parser.error(str(error))
    print(args.mode, "ms" if args.mode == "small" else "MiB/s")
    for number, (a, b, gain) in enumerate(rows, 1):
        print(f"pair {number} A={a:.3f} B={b:.3f} change={gain:+.3f}%")
    a, b, gains = zip(*rows)
    print(f"median A={median(a):.3f} B={median(b):.3f} range={min(gains):+.3f}%..{max(gains):+.3f}%")


if __name__ == "__main__":
    main()
