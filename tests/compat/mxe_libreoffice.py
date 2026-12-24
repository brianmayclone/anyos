#!/usr/bin/env python3
"""LibreOffice Writer starts for the first time, which includes a restart of the
program by itself, gets a line of text and saves it. Takes the options of
mxe_app.py; --app is LibreOffice.app, which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = r"""
wait 75
shot welcome
key esc
wait 5
click 500 400
wait 1
text "Hello anyOS 2 + 2 = 4."
wait 5
# The status bar counts seven words when the program has nothing else to do.
shot typed
key ctrl-s
wait 8
shot save
key ret
wait 10
shot saved
key ctrl-q
wait 8
type "xxd -l 80 $HOME/Documents/*.odt"
wait 2
shot file
expect "504b ?0304"
"""
with tempfile.TemporaryDirectory() as folder:
    steps = Path(folder) / "steps"
    steps.write_text(STEPS)
    raise SystemExit(subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:],
                                     "--run", "mxe run /Applications/LibreOffice.app/Contents/MacOS/soffice --writer &", steps],
                                    env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/LibreOffice"}).returncode)
