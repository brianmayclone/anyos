#!/usr/bin/env python3
"""VLC plays a video with sound. The picture has to move and the sound card has to
receive the tone. Takes the options of mxe_app.py; --app is VLC.app, which is not part
of the repository. The video is made here with ffmpeg."""
import array
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = os.environ.get("STEPS") or r"""
wait 20
click 444 403
wait 5
shot first
wait 3
shot second
wait 12
shot third
"""


def heard(path):
    data = path.read_bytes()[44:]
    pcm = array.array("h", data[:len(data) & ~3])[::2]
    start = next((i for i, v in enumerate(pcm) if abs(v) > 500), None)
    if start is None:
        raise SystemExit("no sound")
    end = max(i for i, v in enumerate(pcm) if abs(v) > 500)
    whole, part = pcm[start + 4800:end - 4800], pcm[end - 100800:end - 4800]
    # For the first seconds VLC plays up to one percent faster or slower, until the sound
    # fits the picture. So only the end has the exact tone.
    crossings = sum(a < 0 <= b for a, b in zip(part, part[1:]))
    jump, silent, quiet = max(abs(a - b) for a, b in zip(whole, whole[1:])), 0, 0
    for v in whole:
        quiet = 0 if v else quiet + 1
        silent = max(silent, quiet)
    print(f"sound: {len(whole) / 48000:.1f} s, {crossings / 2} Hz at the end, largest step {jump} of {max(whole)}, "
          f"silent for {silent} frames", flush=True)
    if len(whole) < 15 * 48000 or abs(crossings / 2 - 440) > 1 or jump > max(whole) * .07 or silent > 20:
        raise SystemExit("wrong sound")
    print("PASS the tone of the video without a gap", flush=True)


with tempfile.TemporaryDirectory() as folder:
    steps, sound, clip = (Path(folder) / name for name in ("steps", "sound.wav", "clip.mp4"))
    steps.write_text(STEPS)
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=480x270:rate=25", "-f", "lavfi", "-i",
                    "sine=frequency=440:sample_rate=44100", "-t", "40", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", clip], check=True)
    status = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--audio-capture", sound,
                             "--file", f"{clip}=/Users/Shared/clip.mp4",
                             "--run", "mxe run /Applications/VLC.app/Contents/MacOS/VLC /Users/Shared/clip.mp4 &", steps],
                            env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/VLC"}).returncode
    if not status:
        if os.environ.get("SOUND"):
            Path(os.environ["SOUND"]).write_bytes(sound.read_bytes())
        heard(sound)
    raise SystemExit(status)
