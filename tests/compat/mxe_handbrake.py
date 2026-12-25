#!/usr/bin/env python3
"""HandBrake converts a video. The result goes to an FTP server of this computer,
where ffmpeg compares it with the source. Takes the options of mxe_app.py; --app is
HandBrake.app, which is not part of the repository. The video is made here with ffmpeg."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from ftp_files import Server

# The preset is the first one, "Fast 1080p30". The first start translates the program.
STEPS = r"""
wait 42
click 450 262
wait 1
shot source
click 840 634
wait 9
shot summary
click 244 89
wait 30
shot converted
key ctrl-q
wait 4
click 500 400
type "ftp 10.0.2.100"
wait 3
type "put /Users/brian/Movies/clip.mp4 /made.mp4"
wait 8
type "bye"
wait 2
shot sent
"""


def ffmpeg(*arguments):
    return subprocess.run(["ffmpeg", "-hide_banner", *map(str, arguments)], check=True, capture_output=True, text=True).stderr


with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    files, clip = folder / "files", folder / "clip.mp4"
    files.mkdir()
    (folder / "steps").write_text(STEPS)
    ffmpeg("-f", "lavfi", "-i", "testsrc2=size=480x270:rate=25", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100",
           "-t", "20", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", clip)
    server = Server(files)
    done = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--file", f"{clip}=/Users/Shared/clip.mp4",
                           "--run", "cp /Users/Shared/clip.mp4 $HOME/Desktop/clip.mp4 && mxe run /Applications/HandBrake.app/Contents/MacOS/HandBrake",
                           "--netdev", server.netdev(), folder / "steps"], env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/HandBrake"})
    if done.returncode:
        raise SystemExit(done.returncode)
    made = files / "made.mp4"
    if not made.exists():
        raise SystemExit("no video arrived")
    ffmpeg("-xerror", "-i", made, "-f", "null", "-")
    alike = float(re.search(r"All:([0-9.]+)", ffmpeg("-i", made, "-i", clip, "-lavfi", "[0:v][1:v]ssim", "-f", "null", "-"))[1])
    loud = [float(re.search(r"mean_volume: (-?[0-9.]+)", ffmpeg("-i", f, "-vn", "-af", "volumedetect", "-f", "null", "-"))[1]) for f in (clip, made)]
    print(f"picture {alike:.3f} alike, sound {loud[0]} dB and {loud[1]} dB", flush=True)
    if alike < .95 or abs(loud[0] - loud[1]) > 1:
        raise SystemExit("the video has changed")
    print("PASS the converted video", flush=True)
