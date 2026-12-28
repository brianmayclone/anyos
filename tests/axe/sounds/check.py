#!/usr/bin/env python3
"""Check one AXE sound test log and its saved recordings.

The app asks for HE-AAC and checks the decoded sound. Inspect the file as
well, since decoding alone cannot tell whether the writer marked it as LC.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess


# Match the order of the recording tests in Main.java.
CASES = ((44100, 2), (48000, 2), (16000, 2), (44100, 1), (44100, 6))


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
    if results != [0] or cases != [f"{rate}-{channels}" for rate, channels in CASES]:
        raise ValueError("expected one successful run with all five recordings")
    if len(times) != len(cases) or any(abs(t - 3_000_000) >= 80_000 for t in times):
        raise ValueError("missing or invalid recording timestamps")


def check_recording(path, rate, channels):
    report = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "a", "-show_entries",
        "stream=codec_name,profile,sample_rate,channels,duration,nb_frames:packet=pts",
        "-of", "json", path.resolve(),
    ]))
    stream, = report["streams"]
    if (stream["codec_name"], stream["profile"], stream["sample_rate"], stream["channels"]) != (
            "aac", "LC", str(rate), channels):
        raise ValueError(f"{path.name}: expected AAC-LC at {rate} Hz with {channels} channels, got {stream}")
    pts = [packet["pts"] for packet in report["packets"]]
    if not 2.92 < float(stream["duration"]) < 3.08 or len(pts) < 2 or len(pts) != int(stream["nb_frames"]):
        raise ValueError(f"{path.name}: incomplete three-second recording")
    if any(a >= b for a, b in zip(pts, pts[1:])):
        raise ValueError(f"{path.name}: packet timestamps must increase")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("log", type=Path)
    cli.add_argument("recordings", type=Path, help="directory with all five cache files, or just 44100-1.m4a")
    args = cli.parse_args()
    check_log(args.log)
    if args.recordings.is_dir():
        for rate, channels in CASES:
            check_recording(args.recordings / f"{rate}-{channels}.m4a", rate, channels)
        print("PASS guest log and five saved AAC-LC recordings with increasing packet timestamps")
    else:
        check_recording(args.recordings, 44100, 1)
        print("PASS guest log and saved mono AAC-LC recording after HE request")
