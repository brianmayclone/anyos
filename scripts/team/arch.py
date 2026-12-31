#!/usr/bin/env python3
"""What a branch adds against the architecture rules, compared with main.

  arch.py [FOLDER] [--base origin/main]

Ends with 1 if something needs work. Only what the branch makes worse counts,
old debts stay out. The rules are in build/claude-handover/architektur.md.
"""
import argparse
import re
import subprocess
import sys

NEW, LARGE = 800, 1500  # lines
SOURCE = re.compile(r"\.(rs|c|h|m|cpp|hpp|java|js|py|asm|S)$")
SKIP = re.compile(r"(^|/)(third_party|tests?|kunit|generated)/|_tables?\.|(^|/)tables?\.")
PROGRAM = re.compile(r"^(?:apps|bin|system)/[^/]+")
LAYER = re.compile(r"^(?:libs/lib(?:wxe|lxe|mxe)core|libs/libaxe|system/(?:wxe|lxe|mxe|axe)|bin/(?:wxe|lxe|mxe|axe))\b")


def check(old, new, files, added):
    """old and new give the lines of a file (0: not there), added its new lines"""
    found = []
    for path in files:
        before, after = old(path), new(path)
        if not after or not SOURCE.search(path) or SKIP.search(path):
            continue
        if not before and after > NEW:
            found.append(f"{path}: new file with {after} lines, split it by task (at most {NEW})")
        elif before <= LARGE < after or before > LARGE and after > before + 20:
            found.append(f"{path}: grows from {before} to {after} lines, put the new part into its own module")
        for line in added(path):
            if re.search(r'#\[path\s*=\s*"(\.\./)+', line) and PROGRAM.match(path):
                found.append(f"{path}: takes in source of another folder, use a library: {line.strip()}")
            if path.startswith("libs/") and re.search(r'path\s*=\s*"[./]*/(apps|bin|system)/', line):
                found.append(f"{path}: a library must not depend on a program: {line.strip()}")
            if LAYER.match(path) and re.search(r"\b(amdgpu|i915|nouveau|virtio_gpu)\b", line, re.I):
                found.append(f"{path}: a compatibility layer must not know a graphics driver: {line.strip()[:100]}")
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", nargs="?", default=".")
    parser.add_argument("--base", default="origin/main")
    args = parser.parse_args()

    def git(*words, ok=False):
        done = subprocess.run(["git", "-C", args.folder, *words], capture_output=True, text=True, errors="replace")
        if done.returncode and not ok:
            sys.exit(done.stderr.strip())
        return done.stdout

    base = git("merge-base", args.base, "HEAD").strip()
    files = git("diff", "--name-only", "--no-renames", "--diff-filter=AM", base, "HEAD").splitlines()
    names = git("diff", "--name-status", "-M", "--diff-filter=R", base, "HEAD").splitlines()
    moved = {line.split("\t")[2]: line.split("\t")[1] for line in names}
    found = check(lambda p: git("show", f"{base}:{moved.get(p, p)}", ok=True).count("\n"),
                  lambda p: git("show", f"HEAD:{p}", ok=True).count("\n"), files,
                  lambda p: [l[1:] for l in git("diff", "-U0", "-M", base, "HEAD", "--", p).splitlines()
                             if l.startswith("+") and not l.startswith("+++")] if p not in moved else [])
    print("\n".join(found) or f"{len(files)} files, nothing against the architecture rules")
    sys.exit(bool(found))


if __name__ == "__main__":
    main()
