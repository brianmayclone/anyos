#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Extract WXE service, exception and exit markers from a guest serial log."""
import argparse
import re
import sys


# Preserve only the numeric marker prefix. A service trace has no process ID,
# and the thread handling an exception need not be the process leader.
MARKER = re.compile(
    rb"(?:\[([0-9]{1,12})\] )?"
    rb"(wxe (?:svc 0x[0-9a-fA-F]{4,8}"
    rb"|refused: P[0-9]{1,10} service 0x[0-9a-fA-F]{4,8} error [0-9]{1,10}"
    rb"|exception: T[0-9]{1,10} 0x[0-9a-fA-F]{8}"
    rb"|run: process [0-9]{1,10} exited with [0-9]{1,10}))(?= |\r?\n)"
)


def extract(lines):
    for number, line in enumerate(lines, 1):
        if not line.endswith(b'\n'):
            continue
        match = MARKER.match(line)
        if match:
            tick = match[1].decode('ascii') if match[1] else '-'
            yield f"line={number} tick={tick} {match[2].decode('ascii')}"


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('log', type=argparse.FileType('rb'), help='serial log or - for stdin')
    args = parser.parse_args()
    found = False
    for record in extract(args.log):
        print(record)
        found = True
    sys.exit(0 if found else 1)
