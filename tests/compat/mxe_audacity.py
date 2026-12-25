#!/usr/bin/env python3
"""Audacity 4 generates a tone, plays it and exports it. The sound card records what
is heard. Takes the options of mxe_app.py; --app is "Audacity 4.app", which is not part
of the repository."""
import array
import os
from pathlib import Path
import subprocess
import sys
import tempfile

# More clicks than the welcome window has pages: a busy computer loses some of them.
# When the window is gone, they meet an empty project. The new project opens while
# the welcome window is still there and must not cover it.
STEPS = r"""
wait 45
click 713 620
wait 2
key ctrl-n
wait 14
click 713 620
wait 2
click 713 620
wait 2
click 713 620
wait 2
click 713 620
wait 2
click 713 620
wait 2
click 713 620
wait 2
click 713 620
wait 2
click 713 620
wait 2
click 583 620
wait 2
click 583 620
wait 3
click 390 12
wait 2
click 440 44
wait 2
click 457 12
wait 2
click 463 184
wait 5
click 677 256
wait 2
shot popup
click 500 559
wait 1
click 651 589
wait 5
key spc
wait 4
shot playing
key spc
wait 3
shot stopped
key ctrl-shift-e
wait 4
shot save
click 618 562
wait 4
shot export
click 789 635
wait 6
shot exported
key ctrl-q
wait 3
shot quit
click 420 472
wait 5
# The project from the first start has a window and a question of its own.
shot second
click 420 472
wait 8
shot after
type "xxd -l 12 $HOME/Documents/Audacity4/Untitled.aiff"
wait 2
shot file
expect "464f ?524d"
"""


def heard(path):
    data = path.read_bytes()[44:]
    pcm = array.array("h", data[:len(data) & ~3])[::2]
    start = next((i for i, v in enumerate(pcm) if abs(v) > 500), None)
    if start is None:
        raise SystemExit("no sound")
    part = pcm[start + 4800:start + 4800 + 96000]
    crossings = sum(a < 0 <= b for a, b in zip(part, part[1:]))
    jump = max(abs(a - b) for a, b in zip(part, part[1:]))
    if len(part) < 96000 or abs(crossings / 2 - 440) > 2 or jump > max(part) * .07:
        raise SystemExit(f"wrong sound: {len(part)} frames, {crossings / 2} Hz, largest step {jump} of {max(part)}")
    print("PASS two seconds of 440 Hz without a gap", flush=True)


with tempfile.TemporaryDirectory() as folder:
    steps, sound = Path(folder) / "steps", Path(folder) / "sound.wav"
    steps.write_text(STEPS)
    status = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--audio-capture", sound,
                             "--run", 'mxe run "/Applications/Audacity 4.app/Contents/MacOS/audacity" &', steps],
                            env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/Audacity"}).returncode
    if not status:
        heard(sound)
    raise SystemExit(status)
