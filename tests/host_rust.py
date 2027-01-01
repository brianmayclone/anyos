#!/usr/bin/env python3
"""Builds and runs every Rust test of tests/ that needs nothing but rustc.

  tests/host_rust.py                 all, as scripts/ci-tests.sh does
  tests/host_rust.py tests/a.rs ...  only these

They are found by themselves, there is no list to forget one in. The tests may
also be in a source file that a program in tests/ includes.
host_rust_skip.txt names the exceptions with their reason: tests that need a
prepared environment run in ci-tests.sh, broken ones wait for their owner.
A test that needs a condition says so in its first lines:
    // rustc --cfg 'feature="ps2-synaptics"'
"""
import concurrent.futures
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SKIP = ROOT / "tests/host_rust_skip.txt"
OUT = ROOT / "build/ci-tests/rust"
USUAL = ["--edition", "2021", "-Awarnings", "--test", "-O"]
LONGEST = 300


def options(text):
    """The --cfg words of the rustc line at the top, for example feature="ps2-synaptics"."""
    top = "\n".join(text.splitlines()[:12])
    found = re.findall(r"""rustc [^\n]*?--cfg '([^']+)'""", top)
    return [word for cfg in found for word in ("--cfg", cfg)]


def skipped():
    """{file: reason}"""
    found = {}
    for line in SKIP.read_text().splitlines():
        if line and not line.startswith("#"):
            name, _, reason = line.partition(" ")
            if not reason.strip():
                sys.exit(f"{SKIP.name}: {name} needs a reason")
            found[name] = reason.strip()
    return found


def modules(name, text):
    """The files that a file includes as modules, as far as they exist"""
    folder = (ROOT / name).parent
    found, path = [], None
    inside = [("", folder)]  # indentation and folder of the modules around a line
    for line in text.splitlines():
        indent = line[:len(line) - len(line.lstrip())]
        if len(inside) > 1 and line.rstrip() == inside[-1][0] + "}":
            inside.pop()
        elif match := re.match(r'\s*#\[path\s*=\s*"([^"]+)"\]', line):
            path = match[1]
        elif match := re.match(r'\s*include!\("([^"]+)"', line):
            found.append(folder / match[1])
        if match := re.search(r"(?:^|[\s\]])mod (\w+)\s*(;|\{\s*$)", line):
            here = inside[-1][1]
            if match[2] != ";":
                inside.append((indent, here / (path or match[1])))
            elif path:
                found.append(here / path)
            else:
                # Beside mod.rs and main.rs, or in a folder named like the file
                found += [place / end for place in (here, here / Path(name).stem)
                          for end in (f"{match[1]}.rs", f"{match[1]}/mod.rs")]
            path = None
    names = {os.path.relpath(os.path.normpath(file), ROOT) for file in found}
    return {n for n in names if (ROOT / n).is_file()} - {name}


def tested(name, text, seen):
    """Whether the program has a test, its own or one in a source file that it includes"""
    if "#[test]" in text:
        return True
    for part in modules(name, text) - seen:
        seen.add(part)
        if tested(part, (ROOT / part).read_text(errors="replace"), seen):
            return True
    return False


def find():
    def git(*args):
        return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, text=True).stdout.split()

    names = git("ls-files", "-co", "--exclude-standard", "tests/*.rs")
    texts = {n: (ROOT / n).read_text() for n in names if (ROOT / n).is_file()}
    # Source files can include their tests from tests/, too.
    others = git("grep", "--untracked", "-lE", r'#\[path = "[^"]*tests/', "--", "*.rs", ":!tests", ":!third_party")
    parts = {part for n, t in {**texts, **{n: (ROOT / n).read_text() for n in others}}.items() for part in modules(n, t)}
    # Cargo runs what lies in the folders of a package, and the files that its Cargo.toml names.
    for package in (ROOT / "tests").rglob("Cargo.toml"):
        folder, listed = package.parent.relative_to(ROOT), package.read_text()
        parts |= {n for n in texts if n.startswith((f"{folder}/src/", f"{folder}/tests/"))}
        parts |= {os.path.normpath(folder / file) for file in re.findall(r'path\s*=\s*"([^"]+\.rs)"', listed)}
    return {n: t for n, t in texts.items() if n not in parts and tested(n, t, {n})}


def libraries():
    """Libraries without dependencies of their own, for the tests that use them"""
    built = {}
    for name in ("libgpu_abi", "libhttpwire", "libinf", "libpixel", "libregex", "libphysics", "librtf"):
        built[name] = OUT / f"lib{name}.rlib"
        flags = ["--cfg", 'feature="host"'] if name == "libphysics" else []
        subprocess.run(["rustc", "--edition", "2021", "-Awarnings", "-O", "--crate-type", "rlib", "--crate-name", name,
                        *flags, f"libs/{name}/src/lib.rs", "-o", str(built[name])], cwd=ROOT, check=True)
    return built


def run(name, text, version, built):
    binary = OUT / name.removeprefix("tests/").removesuffix(".rs").replace("/", "__")
    env = dict(os.environ, ANYOS_VERSION=version)
    extern = [word for lib, file in built.items() for word in ("--extern", f"{lib}={file}")]
    for command in (["rustc", *USUAL, *options(text), *extern, name, "-o", str(binary)], [str(binary)]):
        try:
            done = subprocess.run(command, cwd=ROOT, env=env, text=True, errors="replace",
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=LONGEST)
        except subprocess.TimeoutExpired:
            return f"took longer than {LONGEST} seconds"
        if done.returncode:
            return done.stdout[-3000:]
    return None


def main():
    os.chdir(ROOT)
    OUT.mkdir(parents=True, exist_ok=True)
    tests, skip = find(), skipped()
    if gone := sorted(set(skip) - set(tests)):
        sys.exit(f"{SKIP.name} names files that are no tests any more: {', '.join(gone)}")
    wanted = [os.path.relpath(Path(a).resolve(), ROOT) for a in sys.argv[1:]] or sorted(set(tests) - set(skip))
    version = subprocess.run([sys.executable, "scripts/version.py"], capture_output=True, text=True, check=True).stdout.strip()
    start, failed = time.time(), []
    built = libraries()
    jobs = int(os.environ.get("CARGO_BUILD_JOBS") or min(8, os.cpu_count() or 1))
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        work = {pool.submit(run, n, tests.get(n) or (ROOT / n).read_text(), version, built): n for n in wanted}
        for done in concurrent.futures.as_completed(work):
            if said := done.result():
                failed.append(work[done])
                print(f"==== {work[done]}\n{said}", file=sys.stderr)
    if failed:
        sys.exit("Failed: " + ", ".join(sorted(failed)))
    print(f"{len(wanted)} Rust tests passed in {time.time() - start:.0f} s, {len(skip)} left out with a reason.")


main()
