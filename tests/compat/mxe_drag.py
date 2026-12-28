#!/usr/bin/env python3
"""Drags files between Finder and a macOS program with the mouse: from Finder into
a view and a table of the program, and out of the program into a folder."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
# Finder opens beside the program. Its list begins below 584.
STEPS = """
expect "size=420x260" 60
wait 2
click 362 725
wait 4
click 148 294
wait 2
drag 300 119 260 480
wait 1
drag 300 584 600 260
expect "dropped /Users/[a-z]+/Documents/B.+r.txt" 10
drag 300 584 800 240
expect "rows .*B.+r.txt" 10
drag 560 260 500 650
expect "ended [1-9]" 10
wait 1
shot copied
"""

cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument("--base", type=Path, required=True)
cli.add_argument("--output", type=Path, required=True)
cli.add_argument("--tests", type=Path, required=True, help="programs built from tests/mxe")
cli.add_argument("--command", type=Path, help="mxe command, if the image has an older one")
args = cli.parse_args()
args.output.mkdir(parents=True)
files = {"steps.txt": STEPS, "one.txt": "ä\n", "two.txt": "given\n"}
for name, text in files.items():
    (args.output / name).write_text(text)
subprocess.run([
    sys.executable, HERE / "mxe_app.py", "--base", args.base, "--output", args.output / "guest", "--cpus", "4",
    *(["--command", args.command] if args.command else []),
    "--file", f"{args.tests / 'drag'}=/Users/Shared/mxe/drag", "--file", f"{args.output / 'one.txt'}=/Users/brian/Documents/Bär.txt",
    "--file", f"{args.output / 'two.txt'}=/Users/Shared/mxe/given.txt",
    "--run", "mxe run /Users/Shared/mxe/drag window &", args.output / "steps.txt"], check=True)
