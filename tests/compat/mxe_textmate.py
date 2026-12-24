#!/usr/bin/env python3
"""TextMate opens a program in C, changes it and saves it. Takes the options of
mxe_app.py; --app is TextMate.app, which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

STEPS = os.environ.get("STEPS") and Path(os.environ["STEPS"]).read_text() or r"""
wait 15
shot open
"""
SOURCE = "#include <stdio.h>\n\nint main(void) {\n    return 0;\n}\n"
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    (folder / "steps").write_text(STEPS)
    (folder / "main.c").write_text(SOURCE)
    raise SystemExit(subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--file", f"{folder}/main.c=/Users/Shared/main.c",
                                     "--run", "mxe run /Applications/TextMate.app/Contents/MacOS/TextMate /Users/Shared/main.c &", folder / "steps"],
                                    env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/TextMate"}).returncode)
