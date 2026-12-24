#!/usr/bin/env python3
"""Audacity 4 records a tone after anyOS has asked once, and plays it. The sound
card of the test machine writes down what is heard. Takes the options of
mxe_app.py; --app is "Audacity 4.app", which is not part of the repository."""
import array
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = """
wait 28
click 713 570
wait 1.2
click 713 570
wait 1.2
click 713 570
wait 1.2
click 713 570
wait 1.2
click 583 570
wait 3
key ctrl-n
wait 7
shot new
key r
allow question
wait 13
shot recording
key spc
wait 3
wait 1
shot recorded
key spc
wait 4
shot playing
key spc
wait 2
"""

with tempfile.TemporaryDirectory() as folder:
    steps = Path(folder) / "steps"
    steps.write_text(STEPS)
    subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--microphone",
                    "--run", 'mxe run "/Applications/Audacity 4.app/Contents/MacOS/audacity" &', steps],
                   env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/Audacity records"}, check=True)
output = next(Path(b) for a, b in zip(sys.argv, sys.argv[1:]) if a == "--output")
data = (output / "sound/played.raw").read_bytes()
pcm = array.array("h", data[:len(data) & ~3])[::2]
start = next((i for i, v in enumerate(pcm) if abs(v) > 500), None)
if start is None:
    raise SystemExit("no sound")
part = pcm[start + 4800:start + 4800 + 144000]
crossings = sum(a < 0 <= b for a, b in zip(part, part[1:]))
jump = max(abs(a - b) for a, b in zip(part, part[1:]))
if len(part) < 144000 or abs(crossings / 3 - 1000) > 2 or jump > max(part) * .15:
    raise SystemExit(f"wrong sound: {len(part)} frames, {crossings / 3} Hz, largest step {jump} of {max(part)}")
print("PASS three seconds of the recorded tone without a gap", flush=True)
