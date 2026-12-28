#!/usr/bin/env python3
"""New code keeps to docs/architecture.md, "Where does new code go?".

Three rules are checked: no file grows too large, no program includes a source
file of another one, and no library depends on an app. What was there before is
listed in source_structure.txt. That list only gets shorter.

  tests/source_structure.py            check, as scripts/ci-tests.sh does
  tests/source_structure.py --shorten  after a cleanup: take out what is solved
"""
import re
import subprocess
import sys
from functools import lru_cache
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
LIST = "tests/source_structure.txt"
MOST = 1500
# A known large file may take small corrections: its limit is the next full step.
STEP = 100
CODE = {".rs", ".c", ".h", ".cpp", ".hpp", ".asm", ".S", ".inc", ".m", ".py", ".sh", ".cmake"}
# Tables and generated files are long because of what they hold.
DATA = re.compile(r"tables?\.(rs|h|c|inc)$|generated|\.lock\.|_font\.rs$")
TEST = re.compile(r"(^|/)(tests?|kunit|[a-z0-9_-]*hosttests|anyrc_tests)/|(^|/|_)tests?\.(rs|c|py)$")
RULE = 'See "Where does new code go?" in docs/architecture.md.'


def upper(size):
    return -(-size // STEP) * STEP


def normal(path):
    parts = []
    for part in PurePosixPath(path).parts:
        if part == ".." and parts:
            parts.pop()
        elif part not in (".", ".."):
            parts.append(part)
    return "/".join(parts)


def findings(files, read):
    """{(rule, text): size or None} for the given names of files."""
    files = [f for f in files if not f.startswith("third_party/") and not TEST.search(f)]
    crates = {f[: -len("/Cargo.toml")] for f in files if f.endswith("/Cargo.toml")}

    @lru_cache(None)
    def crate(folder):
        while folder and folder not in crates:
            folder = folder.rpartition("/")[0]
        return folder

    found = {}
    for name in files:
        folder = name.rpartition("/")[0]
        if name.endswith("/Cargo.toml"):
            if name.startswith("libs/"):
                for path in re.findall(r'^[^#\n]*\bpath\s*=\s*"([^"]+)"', read(name), re.M):
                    target = normal(f"{folder}/{path}")
                    if target.startswith("apps/"):
                        found["library", f"{folder} -> {target}"] = None
            continue
        if PurePosixPath(name).suffix not in CODE:
            continue
        text = read(name)
        if not DATA.search(name) and (size := len(text.splitlines())) > MOST:
            found["size", name] = size
        if not name.endswith(".rs"):
            continue
        for path in re.findall(r'^\s*#\[path\s*=\s*"([^"]+)"\]', text, re.M) + re.findall(
            r'^\s*include!\(\s*"([^"]+\.rs)"', text, re.M
        ):
            target = normal(f"{folder}/{path}")
            own, other = crate(folder), crate(target.rpartition("/")[0])
            if own == other or (own == "kernel" and target.startswith("drivers/")):
                continue
            found["include", f"{name} -> {target}"] = None
            if own.startswith("libs/") and target.startswith("apps/"):
                found["library", f"{own} -> {other}"] = None
    return found


def parse(text):
    known = {}
    for line in text.splitlines():
        if line and not line.startswith("#"):
            rule, rest = line.split(" ", 1)
            if rule == "size":
                size, rest = rest.split(" ", 1)
                known[rule, rest] = int(size)
            else:
                known[rule, rest] = None
    return known


def write(known):
    head = (
        "# What does not keep to the rules of docs/architecture.md yet. This list only gets\n"
        "# shorter. After a cleanup: python3 tests/source_structure.py --shorten\n"
    )
    lines = [f"{r} {s} {t}" if r == "size" else f"{r} {t}" for (r, t), s in sorted(known.items())]
    (ROOT / LIST).write_text(head + "\n".join(lines) + "\n")


def problems(found, known):
    """What is new or has grown."""
    out = []
    for (rule, text), size in sorted(found.items()):
        if rule == "size" and (rule, text) not in known:
            out.append(f"{text} has {size} lines, {MOST} are allowed.\n"
                       "  Split it by task: a module of its own for each, with a name that says what it does.")
        elif rule == "size" and size > known[rule, text]:
            out.append(f"{text} has {size} lines, {known[rule, text]} are allowed because it was large before.\n"
                       "  Put the new code into a module beside it, or move a finished task out of the file.")
        elif (rule, text) in known:
            continue
        elif rule == "include":
            target = text.split(" -> ")[1]
            where = (f"Make it a public module of {'/'.join(target.split('/')[:2])} and add that to Cargo.toml."
                     if target.startswith("libs/")
                     else "Move what both need into a library in libs/ that fits, or into a new one, and let both use it.")
            out.append(f"{text}\n  This includes a source file of another program. {where}")
        elif rule == "library":
            out.append(f"{text}\n  A library must not know an app. Move the needed part from the app into a library.")
    return out


def shortened(found, known):
    """The list without what is solved. Nothing is added and no limit raised."""
    return {k: min(s, upper(found[k])) if k[0] == "size" else None for k, s in known.items() if k in found}


def longer(known, before):
    """Entries that somebody added to the list or made larger."""
    return [t for (r, t), s in known.items() if (r, t) not in before or (r == "size" and s > before[r, t])]


def git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True)


def self_test():
    long = "x\n" * (MOST + 1)
    tree = {
        "apps/a/Cargo.toml": "", "apps/a/src/main.rs": '#[path = "own.rs"]\nmod own;\n#[path = "../../../apps/b/src/x.rs"]\nmod x;\n',
        "apps/b/Cargo.toml": "", "apps/b/src/x.rs": '// #[path = "../../a/src/main.rs"]\n',
        "libs/l/Cargo.toml": '[dependencies]\nb = { path = "../../apps/b" }\nm = { path = "../m" }\n# c = { path = "../../apps/a" }\n',
        "kernel/Cargo.toml": "", "kernel/src/d.rs": '#[path = "../../drivers/usb/x.rs"]\nmod x;\n',
        "libs/l/src/big.rs": long, "libs/l/src/tables.rs": long, "libs/l/tests/big.rs": long, "third_party/z/big.c": long,
        "libs/l/src/edge.rs": "x\n" * MOST,
    }
    found = findings(list(tree), tree.get)
    include = ("include", "apps/a/src/main.rs -> apps/b/src/x.rs")
    library, size = ("library", "libs/l -> apps/b"), ("size", "libs/l/src/big.rs")
    assert found == {include: None, library: None, size: MOST + 1}, found
    assert len(problems(found, {})) == 3
    known = {include: None, library: None, size: MOST + STEP, ("size", "gone.rs"): 2000}
    assert parse("# note\nsize 1600 a b.rs\ninclude x -> y\n") == {("size", "a b.rs"): 1600, ("include", "x -> y"): None}
    assert problems(found, known) == []
    assert len(problems({size: MOST + STEP + 1}, known)) == 1
    less = shortened({size: MOST + 1}, known)
    assert less == {size: MOST + STEP} and longer(less, known) == []
    assert longer({size: 1700}, known) == [size[1]] and longer({("include", "n"): None}, known) == ["n"]


def main():
    self_test()
    names = git("ls-files", "-z").stdout.split("\0")
    files = [n for n in names if n and (ROOT / n).is_file()]
    found = findings(files, lambda n: (ROOT / n).read_text(errors="replace"))
    path = ROOT / LIST
    if not path.exists():  # only when the rules begin
        write({k: upper(s) if s else None for k, s in found.items()})
    known = parse(path.read_text())
    if "--shorten" in sys.argv:
        write(shortened(found, known))
        return
    bad = problems(found, known)
    # Not with origin/main itself: it may have moved on since this branch began.
    base = git("merge-base", "HEAD", "origin/main").stdout.strip() or "origin/main"
    before = git("show", f"{base}:{LIST}")
    if before.returncode == 0:
        bad += [f"{t}\n  {LIST} must not get longer. Take the entry out and solve the cause." for t in longer(known, parse(before.stdout))]
    solved = [t for (r, t) in known if (r, t) not in found]
    if bad:
        print("\n".join(bad), file=sys.stderr)
        sys.exit(f"{len(bad)} new against the structure of the sources. {RULE}")
    if solved:
        print(f"Solved, please run tests/source_structure.py --shorten: {', '.join(solved)}")
    count = {r: sum(k[0] == r for k in found) for r in ("size", "include", "library")}
    print(f"Structure: {count['size']} large files, {count['include']} shared source files, "
          f"{count['library']} libraries that know an app. None is new.")


main()
