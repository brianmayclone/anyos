#!/usr/bin/env python3
"""TextMate opens a C file, edits and saves it, quits, and opens it again. Takes the
options of mxe_app.py; --app is the program, which is not part of the repository.
The first start translates the program and takes half a minute."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

START = 'mxe run "/Applications/TextMate.app/Contents/MacOS/TextMate" $HOME/small.c'
STEPS = f"""
wait 32
click 600 400
key ctrl-up
type "// Hallo aus TextMate"
wait 1
shot typed
key ctrl-s
wait 2
key ctrl-q
wait 9
click 500 590
type "cat $HOME/small.c"
wait 1
shot saved
expect "Hallo aus TextMate\\s+int main"
type {START!r}
wait 12
shot again
key ctrl-q
wait 3
shot end
"""
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    (folder / "steps").write_text(STEPS)
    (folder / "small.c").write_text("int main(void) {\n  return 1;\n}\n")
    raise SystemExit(subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:],
                                     "--file", f"{folder}/small.c=/Users/Shared/small.c", "--run", f"cp /Users/Shared/small.c $HOME/small.c && {START}", folder / "steps"],
                                    env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/TextMate"}).returncode)
