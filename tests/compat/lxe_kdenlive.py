"""Measure where a frame is lost in the Kdenlive 22.12 single-clip test.

Generate a two-second clip, import it at its native frame rate, insert it on
an empty timeline, then use Generate Script and Render to File on Full project.

  ffmpeg -f lavfi -i testsrc2=s=320x240:r=25:d=2 -f lavfi \
    -i sine=frequency=440:duration=2 -c:v libx264 -c:a aac clip.mp4
  python3 tests/compat/lxe_kdenlive.py clip.mp4 export.mlt final.mp4

The default requires all 50 frames. Pass --timeline-frames 49 to reproduce
the short insertion via V in Debian Bookworm. Never infer the timeline
duration from the MP4 container or the length of the background track.

Use --log on the serial log of a single run to check teardown. Capture
through Ctrl+Q, Do Not Save, and the return to the shell (or timeout).

For the control, launch a fresh project, dismiss the optional packages
prompt and press Ctrl+Q without importing or exporting anything.

  python3 tests/compat/lxe_kdenlive.py --empty-log serial.log
"""

import argparse
from fractions import Fraction
import json
from pathlib import Path
import re
import subprocess
import xml.etree.ElementTree as ET


def check(ok, message):
    if not ok:
        raise ValueError(message)


def probe(path):
    raw = subprocess.check_output([
        "ffprobe", "-v", "error", "-count_frames", "-show_streams", "-of", "json", path,
    ])
    streams = json.loads(raw)["streams"]
    video, = [s for s in streams if s["codec_type"] == "video"]
    audio, = [s for s in streams if s["codec_type"] == "audio"]
    check(video["codec_name"] == "h264" and audio["codec_name"] == "aac", "expected H.264/AAC")
    check((video["width"], video["height"]) == (320, 240), "unexpected resolution")
    check(Fraction(video["avg_frame_rate"]) == 25, "expected 25 fps")
    return int(video["nb_read_frames"]), Fraction(audio["duration"])


def frame(value):
    if ":" not in value:
        return int(value)
    hours, minutes, seconds = value.split(":")
    index = (int(hours) * 3600 + int(minutes) * 60 + Fraction(seconds)) * 25
    check(index.denominator == 1, f"not aligned to 25 fps: {value}")
    return int(index)


def span(node):
    check(frame(node.attrib["in"]) == 0, "expected insertion from first frame")
    return frame(node.attrib["out"]) + 1  # MLT out is inclusive.


def inspect_mlt(path, clip):
    root = ET.parse(path).getroot()
    profile, = root.findall("profile")
    check(int(profile.attrib["frame_rate_num"]) == 25 * int(profile.attrib["frame_rate_den"]) > 0,
          "MLT profile is not 25 fps")
    sources = {p.attrib["id"] for p in root.findall("producer")
               if Path(p.findtext("property[@name='resource']", "")).name == clip.name}
    entries = []
    bins = []
    for playlist in root.findall("playlist"):
        for entry in playlist.findall("entry"):
            if entry.get("producer") in sources:
                check(playlist.find("blank") is None, "unexpected gap before or after clip")
                (bins if playlist.get("id") == "main_bin" else entries).append(span(entry))
    check(bins == [50], f"expected one 50-frame bin clip, got {bins}")
    check(len(entries) == 2 and entries[0] == entries[1], f"expected matching A/V tracks, got {entries}")
    consumer, = root.findall("consumer")
    return entries[0], span(consumer)


def check_exit(path, *, empty=False):
    # The render helper double-forks, so follow the successful exec's TID
    # rather than treating the immediate child's wait status as its result.
    session = ("dbus-run-session", "dbus-daemon", "kdenlive")
    workers = ("kdenlive_render", "melt-7")
    names = session if empty else session + workers
    launched = {}
    finished = {}
    with path.open("rb") as stream:
        for line in stream:
            start = re.search(rb"lxe linux execve: tid=(\d+) linux='/usr/bin/([^']+)'", line)
            if start:
                name = start[2].decode(errors="replace")
                if empty:
                    check(name not in workers, f"unexpected render worker in empty project: {name}")
                if name in names:
                    check(name not in launched, f"expected one launch of {name}")
                    launched[name] = int(start[1])
            end = re.search(rb"lxe exit: tid=(\d+) parent=\d+ code=(-?\d+) ", line)
            if end and int(end[1]) in launched.values():
                finished[int(end[1])] = int(end[2])
    check(set(launched) == set(names), f"missing launches: {sorted(set(names) - launched.keys())}")
    for name in names:
        tid = launched[name]
        print(f"{name} tid={tid} exit={finished.get(tid, 'unobserved')}")
    check(all(tid in finished for tid in launched.values()), "incomplete process teardown")
    # dbus-run-session stops its daemon via SIGTERM on normal shutdown.
    for name in names:
        if name != "dbus-daemon":
            check(finished[launched[name]] == 0, f"{name} returned a failure status")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "mlt", "output"):
        parser.add_argument(name, type=Path, nargs="?")
    logs = parser.add_mutually_exclusive_group()
    logs.add_argument("--log", type=Path)
    logs.add_argument("--empty-log", type=Path)
    parser.add_argument("--timeline-frames", type=int, choices=(49, 50))
    args = parser.parse_args()
    if args.empty_log:
        if args.source or args.timeline_frames:
            parser.error("--empty-log only checks a run without a render")
        check_exit(args.empty_log, empty=True)
        return
    if not args.output:
        parser.error("provide source, mlt and output for a render test")
    source, _ = probe(args.source)
    tracks, requested = inspect_mlt(args.mlt, args.source)
    actual, audio = probe(args.output)
    print(f"source={source} bin=50 timeline={tracks} consumer={requested} "
          f"decoded={actual} audio={float(audio):.3f}s")
    check(source == 50, "source clip must contain 50 frames")
    check(requested == tracks, "render range differs from timeline")
    check(actual == requested, "decoded length differs from MLT render request")
    check(abs(audio - Fraction(actual, 25)) < Fraction(1, 25), "audio differs by at least one frame")
    if args.log:
        check_exit(args.log)
    check(tracks == (args.timeline_frames or 50), "unexpected insertion length")


if __name__ == "__main__":
    main()
