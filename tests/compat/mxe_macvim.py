#!/usr/bin/env python3
"""MacVim edits, saves, runs a command of the shell and scrolls. Takes the options
of mxe_app.py; --app is the folder of MacVim, which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

# Vim passes on to a running command what is typed meanwhile. So each one gets time to end.
STEPS = r"""
wait 13
click 520 110
wait 1
key i
type "Hallo aus MacVim"
type "Eine Reihe"
key esc
type ":%s/Reihe/Zeile/"
type ":w /Users/Shared/neu.txt"
wait 2
shot saved
type ":!echo $((6*7)) aus der Shell"
wait 2
shot shell
key ret
type ":r!echo $((6*7)) eingelesen"
wait 2
type ":w"
type ":e /Users/Shared/long.txt"
wait 1
key shift-g
wait 1
move 806 200
wait 1
shot end
click 806 70
wait 1
shot top
type ":q"
wait 3
click 300 560
type "cat /Users/Shared/neu.txt"
wait 1
shot file
expect "Hallo aus MacVim\s+Eine Zeile\s+42 eingelesen"
"""
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    (folder / "steps").write_text(STEPS)
    (folder / "long.txt").write_text("".join(f"Zeile {n}\n" for n in range(1, 501)))
    raise SystemExit(subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:],
                                     "--file", f"{folder}/long.txt=/Users/Shared/long.txt",
                                     "--run", "mxe run /Applications/MacVim.app/Contents/MacOS/MacVim -SUEnableAutomaticChecks 0 &",
                                     folder / "steps"], env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/MacVim"}).returncode)
