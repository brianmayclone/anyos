#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Name files that the build uses but Git does not contain.

    scripts/check_build_inputs.py [BUILD] [TARGET...]

Run it after a build. Such files exist only on this computer, because .gitignore
excludes them or because nobody added them, and a fresh checkout does not build
without them. The list comes from Ninja and from the dependencies that Cargo and
the compilers record. Files that a script opens by itself are not known to them.
Status 1 if there are such files.
"""
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def output(*command):
    return subprocess.run(command, check=True, capture_output=True, text=True).stdout


def recorded(build):
    """Sources in the dependency files (*.d) of finished steps."""
    prefix = f"{ROOT}/"
    for folder, _, names in os.walk(build):
        for name in names:
            if not name.endswith(".d"):
                continue
            text = Path(folder, name).read_text(errors="replace").replace("\\\n", " ")
            for line in text.splitlines():
                if ": " in line and not line.startswith("#"):
                    for path in re.split(r"(?<!\\)\s+", line.split(": ", 1)[1]):
                        path = path.replace("\\ ", " ")
                        if path.startswith(prefix):
                            yield path


def main():
    build = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "build").resolve()
    targets = sys.argv[2:] or ["image"]
    made = {line.rsplit(": ", 1)[0] for line in output("ninja", "-C", build, "-t", "targets", "all").splitlines() if ": " in line}
    used = {path for line in output("ninja", "-C", build, "-t", "inputs", *targets).splitlines()
            for path in shlex.split(line) if path not in made}
    used.update(recorded(build))
    known = set(output("git", "-C", ROOT, "ls-files", "-z", "--recurse-submodules").split("\0"))
    missing = set()
    for path in used:
        full = Path(os.path.normpath(build / path))
        # The build's own files are no sources, and neither are Cargo's folders.
        if build in full.parents or ROOT not in full.parents or not full.is_file():
            continue
        name = full.relative_to(ROOT)
        if str(name) not in known and "target" not in name.parts and str(full) not in made:
            missing.add(str(name))
    for name in sorted(missing):
        ignored = subprocess.run(["git", "-C", ROOT, "check-ignore", "-q", name]).returncode == 0
        print(f"{name}: {'excluded by .gitignore, use git add -f' if ignored else 'not added to Git'}")
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
