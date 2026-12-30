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
expect "dropped /Users/[a-z]+/Documents/Bär Text[.]txt" 10
drag 300 584 800 240
expect "rows .*Bär Text[.]txt" 10
click 285 585
key ctrl-a
shot list-selection
drag 285 585 603 259
wait 1
click 600 516
wait 1
click 280 584
key ctrl-a
shot icon-selection
drag 280 584 603 259
wait 1
shot dropped
click 636 517
wait 1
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
cli.add_argument("--anyui", type=Path, help="override the guest UI library")
cli.add_argument("--finder", type=Path, help="override the guest Finder")
args = cli.parse_args()
args.output.mkdir(parents=True)
files = {"steps.txt": STEPS, "one.txt": "ä\n", "two.txt": "given\n"}
for name, text in files.items():
    (args.output / name).write_text(text)
subprocess.run([
    sys.executable, HERE / "mxe_app.py", "--base", args.base, "--output", args.output / "guest", "--cpus", "4",
    *(["--command", args.command] if args.command else []),
    *(["--anyui", args.anyui] if args.anyui else []),
    *(["--file", f"{args.finder}=/Applications/Finder.app/Finder"] if args.finder else []),
    "--file", f"{args.tests / 'drag'}=/Users/Shared/mxe/drag", "--file", f"{args.output / 'one.txt'}=/Users/brian/Documents/Bär Text.txt",
    "--file", f"{args.output / 'two.txt'}=/Users/Shared/mxe/given.txt",
    "--file", f"{args.output / 'two.txt'}=/Users/brian/Documents/Second.txt",
    "--run", "mxe run /Users/Shared/mxe/drag window &", args.output / "steps.txt"], check=True)

# Only the view reports "dropped". The table has its own "rows" message.
# Check every drop to catch missing, duplicate and unexpected files.
paths = ["/Users/brian/Documents/Bär Text.txt", "/Users/brian/Documents/Second.txt"]
log = (args.output / "guest" / "verify.log").read_bytes()
drops = [line.removeprefix(b"dropped ").decode().split("|")
         for line in log.splitlines() if line.startswith(b"dropped ")]
if [sorted(items) for items in drops] != [paths[:1], paths, paths]:
    raise SystemExit(f"unexpected file drops (single, list, icons): {drops}")
print("PASS single file and both Finder selections")
