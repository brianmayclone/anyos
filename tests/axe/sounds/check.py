#!/usr/bin/env python3
"""Check one AXE sound test log and its saved mono recording.

The app asks for HE-AAC and checks the decoded sound. Inspect the file as
well, since decoding alone cannot tell whether the writer marked it as LC.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess


def check_log(path):
    cases = []
    times = []
    results = []
    with path.open(errors="replace") as log:
        for line in log:
            if "SOUND_TEST" not in line:
                continue
            if "FAILED" in line:
                raise ValueError(line.strip())
            if match := re.search(r"ok times go forward up to (\d+)", line):
                times.append(int(match[1]))
            if match := re.search(r"/cache/(\d+-\d+)\.m4a:", line):
                cases.append(match[1])
            if match := re.search(r"SOUND_TEST failures=(\d+)", line):
                results.append(int(match[1]))
    if results != [0] or cases != ["44100-2", "48000-2", "16000-2", "44100-1", "44100-6"]:
        raise ValueError("expected one successful run with all five recordings")
    if len(times) != len(cases) or any(abs(t - 3_000_000) >= 80_000 for t in times):
        raise ValueError("missing or invalid recording timestamps")


def check_mono(path):
    report = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "a", "-show_entries",
        "stream=codec_name,profile,sample_rate,channels,duration,nb_frames:packet=pts",
        "-of", "json", path.resolve(),
    ]))
    stream, = report["streams"]
    if (stream["codec_name"], stream["profile"], stream["sample_rate"], stream["channels"]) != (
            "aac", "LC", "44100", 1):
        raise ValueError(f"expected mono AAC-LC at 44100 Hz, got {stream}")
    pts = [packet["pts"] for packet in report["packets"]]
    if not 2.92 < float(stream["duration"]) < 3.08 or len(pts) < 2 or len(pts) != int(stream["nb_frames"]):
        raise ValueError("incomplete three-second mono recording")
    if any(a >= b for a, b in zip(pts, pts[1:])):
        raise ValueError("packet timestamps must increase")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("log", type=Path)
    cli.add_argument("mono", type=Path, help="44100-1.m4a from the app cache")
    args = cli.parse_args()
    check_log(args.log)
    check_mono(args.mono)
    print("PASS five AAC recordings and timestamps, HE request saved as mono AAC-LC")
