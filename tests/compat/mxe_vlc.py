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
    part = pcm[start + 48000:start + 48000 + 96000]
    crossings = sum(a < 0 <= b for a, b in zip(part, part[1:]))
    jump = max(abs(a - b) for a, b in zip(part, part[1:]))
    print(f"sound: {len(part)} frames, {crossings / 2} Hz, largest step {jump} of {max(part)}", flush=True)
    if len(part) < 96000 or abs(crossings / 2 - 440) > 2 or jump > max(part) * .07:
        raise SystemExit("wrong sound")
    print("PASS two seconds of 440 Hz without a gap", flush=True)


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
