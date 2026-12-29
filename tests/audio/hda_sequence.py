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


def verify_gap(log, skipped):
    """Compare the source index gap with the visible part of the 64 KiB ring."""
    pause = re.findall(rb"^HDA pause frames=(\d+) elapsed=\d+ empty\r?$", log, re.M)
    gaps = re.findall(rb"^HDA source gap after=(\d+) missing=(\d+)\r?$", log, re.M)
    if len(pause) != 1 or len(gaps) != 1 or gaps[0][0] != pause[0]:
        raise ValueError("unmatched source gap")
    missing = int(gaps[0][1])
    if not 0 < missing < 48000 * 60 or missing * 4 % 65536 != skipped:
        raise ValueError("source gap disagrees with cursor delta")
    print("HDA missing source frames", missing, "visible skipped bytes", skipped)
