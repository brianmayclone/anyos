#!/usr/bin/env python3
"""The lab with a small anyOS guest on this computer (Linux/KVM, OVMF).

    python3 tests/lab/local.py --build build --output build/lab-local [--off | --far]

One test has to pass, one has to be found wrong, one has to run into its
deadline. No guest may be left afterwards. With --off a single guest has to
switch off in order, as a graphics card needs it. That takes over a minute.
With --far a copy of this computer plays the rented one: ssh is replaced by a
shell, everything else is the way to a rented computer.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/drivers"))
import module_boot

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("--build", type=Path, default=ROOT / "build")
parser.add_argument("--output", type=Path, required=True)
parser.add_argument("--off", action="store_true")
parser.add_argument("--far", action="store_true")
args = parser.parse_args()
work = args.output.resolve()
work.mkdir(parents=True, exist_ok=True)
subprocess.run(["rm", "-rf", work / "sysroot", work / "out"], check=True)
image = module_boot.build_image(work, args.build.resolve(), [], [])
READY = r"\[OK\][\s\S]*textmode_console"
tests = [{"name": "start", "expect": READY, "timeout": 60},
         {"name": "wrong", "expect": "never said", "fail": READY, "timeout": 60},
         {"name": "deadline", "expect": "never said", "timeout": 5, "qemu": ["-name", "@files/x"]}]
if args.off:
    tests = [tests[0] | {"patience": 90}]
(work / "job.json").write_text(json.dumps({
    "title": "Trial of the lab: switch off in order" if args.off else "Trial of the lab: one passes, one fails, one is too slow",
    "image": image.name, "memory": 2048, "tests": tests}))
env, on = dict(os.environ), []
if args.far:
    state, tools = work / "state", work / "tools"
    state.mkdir(exist_ok=True)
    tools.mkdir(exist_ok=True)
    (tools / "ssh").write_text('''#!/bin/sh
while [ "$1" = -o ] || [ "$1" = -l ]; do shift 2; done
shift
exec sh -c "$*"
''')
    (tools / "ssh").chmod(0o755)
    env.update(PATH=f"{tools}:{env['PATH']}", ANYOS_LAB_STATE=str(state), ANYOS_LAB_FAR=str(work / "far"))
    (state / "book.json").write_text(json.dumps({"computers": [{"name": "far", "address": "192.0.2.1"}]}))
    commit = subprocess.check_output(["git", "-C", ROOT, "rev-parse", "origin/main"], text=True).strip()
    (work / "manifest.json").write_text(json.dumps({"commit": commit}))
    on = ["--on", "far"]
run = subprocess.run([sys.executable, ROOT / "scripts/lab/lab.py", "run", work / "job.json", "--output", work / "out", *on],
                     env=env)
results = {r["name"]: r for r in json.loads((work / "out/result.json").read_text())}
print(json.dumps(results, indent=1))
assert run.returncode == (0 if args.off else 1)
assert [r["result"] for r in results.values()] == ["PASS", "FAIL", "timeout"][:len(tests)]
assert not args.off or results["start"]["end"] == "switched off"
for name in results:
    assert (work / "out" / name / "screen.png").read_bytes().startswith(b"\x89PNG"), name
assert subprocess.run(["pgrep", "-f", f"file:{work}/"], stdout=subprocess.DEVNULL).returncode == 1, "a guest is left"
print("PASS")
