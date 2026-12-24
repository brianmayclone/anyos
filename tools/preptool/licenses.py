#!/usr/bin/env python3
"""Print the licenses of everything inside the program, for its packages."""
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
run = ["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", str(HERE / "Cargo.toml")]
data = json.loads(subprocess.check_output(run))
packages = {p["id"]: p for p in data["packages"]}
nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
# Only what is linked: no build tools and no parts for tests
found, todo = set(), [data["resolve"]["root"]]
while todo:
    at = todo.pop()
    if at in found:
        continue
    found.add(at)
    todo += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
texts, missing = {}, []
sys.stdout.reconfigure(encoding="utf-8")
for p in sorted((packages[i] for i in found), key=lambda p: (p["name"], p["version"])):
    if p["source"] is None:
        continue
    name = f'{p["name"]} {p["version"]} ({p["license"] or "see below"}) {p["repository"] or ""}'
    folder = Path(p["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "COPYRIGHT")))
    if not files:
        missing.append(name)
    for f in files:
        texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(name)
print("anyOS Install-Preparation\n\n" + (ROOT / "LICENSE").read_text(encoding="utf-8").strip())
print("\n" + "=" * 72 + "\nInter typeface (OFL-1.1)\n\n" + (ROOT / "sysroot/System/fonts/LICENSE-Inter.txt").read_text(encoding="utf-8").strip())
for text, names in texts.items():
    print("\n" + "=" * 72 + "\n" + "\n".join(dict.fromkeys(names)) + "\n\n" + text)
if missing:
    print("\n" + "=" * 72 + "\nLicensed as named, without a text in their package:\n\n" + "\n".join(missing))
