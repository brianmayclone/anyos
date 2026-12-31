# SPDX-License-Identifier: MIT
"""Generate numbered stereo frames for the isolated ALSA file source."""
from array import array
import re
import sys


def numbered_frames(count):
    # Sign carries a 1 kHz square wave. Magnitudes encode a base-2048 index.
    if not 0 <= count <= 48000 * 60:
        raise ValueError("outside the synthetic minute")
    data = array("h")
    for i in range(count):
        high, low = divmod(i, 2048)
        level = 4096 + 16 * high
        data.append(level if i % 48 < 24 else -level)
        data.append(8 + 16 * low)
    if sys.byteorder != "little":
        data.byteswap()
    return data.tobytes()


def verify_gap(log, skipped, *, exact=False):
    """Compare the source index gap with the visible part of the 64 KiB ring."""
    pause = re.findall(rb"^HDA pause frames=(\d+) elapsed=\d+ empty\r?$", log, re.M)
    gaps = re.findall(rb"^HDA source gap after=(\d+) missing=(\d+)\r?$", log, re.M)
    if len(pause) != 1 or len(gaps) != 1 or gaps[0][0] != pause[0]:
        raise ValueError("unmatched source gap")
    missing = int(gaps[0][1])
    gap = missing * 4 if exact else missing * 4 % 65536
    if not 0 < missing < 48000 * 60 or gap != skipped:
        raise ValueError("source gap disagrees with cursor delta")
    print("HDA missing source frames", missing, "visible skipped bytes", skipped)


def verify_discard(log, skipped, *, overtake=False):
    """Match one discard to the observed age limit or buffer overtake."""
    samples = re.findall(rb"HDA discard elapsed=(\d+) tail=(\d+) head=(\d+)\r?$", log, re.M)
    marks = re.findall(rb"^HDA pause frames=(\d+) elapsed=\d+ empty\r?$", log, re.M)
    if len(samples) != 1 or len(marks) != 1 or log.count(b"HDA discard ") != 1:
        raise ValueError("expected one discard and one pause")
    if log.index(b"HDA discard ") > log.index(b"HDA pause frames="):
        raise ValueError("discard logged after pause report")
    elapsed, tail, head = map(int, samples[0])
    if overtake:
        if not 0 < elapsed <= 300 or not 65536 < skipped < 2 * 65536:
            raise ValueError("expected an observed overtake before the age limit")
    elif elapsed <= 300 or not 0 <= skipped <= 65536 - 4096:
        raise ValueError("expected only the stale read condition")
    if tail != int(marks[0]) * 4 % 65536 or head != (tail + skipped) % 65536 or head % 4:
        raise ValueError("discard positions disagree with input replay")
    print("HDA discard elapsed", elapsed, "tail", tail, "head", head)
