#!/usr/bin/env python3
"""KeePassXC creates a database, adds an entry, locks and opens it again. Takes the
options of mxe_app.py; --app is KeePassXC.app, which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = r"""
expect "first_present tid=" 90
wait 10
click 450 386
wait 1
click 180 12
wait 1
shot menu
key down
key down
key down
key down
key down
key down
key right
wait 1
shot submenu
key esc
click 247 439
wait 3
click 623 536
wait 6
click 623 574
wait 6
click 530 245
wait 1
text "Geheim-4711-Wort-Baum-Haus-Wolke"
key tab
wait 1
text "Geheim-4711-Wort-Baum-Haus-Wolke"
wait 1
click 635 574
wait 4
shot save
key ret
wait 4
click 186 81
wait 2
text "Testeintrag"
key tab
text "nutzer"
key tab
text "abc-123"
wait 1
shot entry
click 751 605
wait 2
key ctrl-s
wait 3
key ctrl-l
wait 2
shot locked
type "Geheim-4711-Wort-Baum-Haus-Wolke"
wait 4
shot unlocked
key ctrl-q
wait 3
click 300 560
type "xxd -l 16 $HOME/Passwords.kdbx"
expect "03d9 ?a29a"
"""
with tempfile.TemporaryDirectory() as folder:
    steps = Path(folder) / "steps"
    steps.write_text(STEPS)
    raise SystemExit(subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], steps],
                                    env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/KeePassXC"}).returncode)
