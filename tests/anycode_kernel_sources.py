#!/usr/bin/env python3
"""Checks that new kernel projects of anyOS Studio load everything the kernel needs.

They load only some folders of this repository. The test checks out the same
ones and looks for the path dependencies of the kernel, directly and indirectly.
With --build DIR it also builds the kernel project there, which takes minutes.
"""
import argparse
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = ROOT / "apps/anycode/src/logic/kernel_project.rs"


def constant(name):
    text = TEMPLATE.read_text()
    return re.search(rf'const {name}: &str = r#"(.*?)"#;', text, re.S).group(1)


def folders(makefile):
    line = re.search(r"^ANYOS_KERNEL_FOLDERS := (.*?[^\\])$", makefile, re.S | re.M).group(1)
    return line.replace("\\\n", " ").split()


def dependencies(manifest):
    def tables(part):
        for kind in ("dependencies", "build-dependencies"):
            yield part.get(kind, {})
        for target in part.get("target", {}).values():
            yield from tables(target)

    for table in tables(tomllib.loads(manifest.read_text())):
        for name, what in table.items():
            if isinstance(what, dict) and "path" in what:
                yield name, (manifest.parent / what["path"]).resolve() / "Cargo.toml"


def missing(tree):
    """Path dependencies in this repository that were not checked out."""
    todo, seen, gone = [tree / "kernel/Cargo.toml"], set(), []
    while todo:
        manifest = todo.pop()
        if manifest in seen:
            continue
        seen.add(manifest)
        for name, target in dependencies(manifest):
            if target.exists():
                todo.append(target)
            elif target.is_relative_to(tree):
                gone.append(f"{name}: {target.parent.relative_to(tree)}")
    return gone


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, metavar="DIR", help="new folder outside this repository for a project that is built")
    args = parser.parse_args()
    makefile = constant("MAKEFILE")
    with tempfile.TemporaryDirectory() as temporary:
        project = (args.build or Path(temporary) / "project").resolve()
        if project.is_relative_to(ROOT):
            sys.exit("Cargo would take a project below this repository for a part of it")
        project.mkdir(parents=True)
        tree = project / "anyos"

        def git(*what):
            subprocess.run(["git", "-C", tree, *what], check=True, stdout=subprocess.DEVNULL)

        subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", ROOT, tree], check=True)
        git("sparse-checkout", "set", "--no-cone", *folders(makefile))
        git("checkout", "-q", "-B", "my-kernel", "HEAD")
        if gone := missing(tree):
            sys.exit("Not loaded by new kernel projects:\n  " + "\n  ".join(gone))
        # Cargo asks Git for this file, which a sparse checkout has not loaded.
        if not (tree / ".gitignore").exists():
            sys.exit("New kernel projects do not load .gitignore, Cargo would fail")
        print("All path dependencies of the kernel are loaded")
        if args.build:
            (project / "Makefile").write_text(makefile)
            (project / ".cargo").mkdir()
            (project / ".cargo/config.toml").write_text(constant("CONFIG"))
            (tree / "kernel/Cargo.lock").write_bytes((tree / "Cargo.lock").read_bytes())
            commit = subprocess.check_output(["git", "-C", tree, "rev-parse", "HEAD"], text=True).strip()
            environment = {k: v for k, v in os.environ.items() if k != "RUSTFLAGS"}
            subprocess.run(["make", f"ANYOS={commit}"], cwd=project, env=environment, check=True)


if __name__ == "__main__":
    main()
