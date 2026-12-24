#!/usr/bin/env python3
"""GIMP makes an image, paints two strokes and saves it. The first start asks some
150 plug-ins what they do. Takes the options of mxe_app.py; --app is GIMP.app,
which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = r"""
wait 100
click 598 591
wait 3
key ctrl-n
wait 5
shot new
key ret
wait 6
drag 250 200 480 420
wait 2
drag 480 200 250 420
wait 2
shot painted
key ctrl-s
wait 6
shot save
key ret
wait 8
shot saved
key ctrl-q
wait 6
type "xxd -l 16 $HOME/Desktop/Untitled.xcf"
expect "6769 ?6d70 ?2078 ?6366"
"""
with tempfile.TemporaryDirectory() as folder:
    steps = Path(folder) / "steps"
    steps.write_text(STEPS)
    raise SystemExit(subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], steps],
                                    env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/GIMP"}).returncode)
