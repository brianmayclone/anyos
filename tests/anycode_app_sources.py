#!/usr/bin/env python3
"""Checks that apps made with anyOS Studio load every library they need.

Their Makefile loads the paths in libs/app-libraries.txt. The test runs it
against this repository, at the last commit, and then looks for path
dependencies and included source files that were not loaded.
"""
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

import anycode_kernel_sources as kernel

ROOT = kernel.ROOT
TEMPLATE = ROOT / "apps/anycode/src/logic/app_project.rs"
# A module that only exists with a feature, which apps do not switch on.
OPTIONAL = re.compile(r"#\[cfg\(feature[^\n]*\]\s*(?:pub(?:\([a-z]+\))? )?mod (\w+);")
INCLUDED = re.compile(r'(?:#\[path\s*=\s*|include(?:_str|_bytes)?!\(\s*)"([^"]+)"')


def missing(tree):
    """What the libraries of an app refer to in this repository, but was not loaded."""
    todo, seen, gone = [tree / "libs/libanyui_client/Cargo.toml", tree / "libs/stdlib/Cargo.toml"], set(), []
    while todo:
        manifest = todo.pop()
        if manifest in seen:
            continue
        seen.add(manifest)
        optional = {name for name, what in tomllib.loads(manifest.read_text()).get("dependencies", {}).items()
                    if isinstance(what, dict) and what.get("optional")}
        needed = [target for name, target in kernel.dependencies(manifest) if name not in optional]
        todo += [target for target in needed if target.exists()]
        sources = manifest.parent / "src"
        unused = {sources / f"{name}.rs" for name in OPTIONAL.findall((sources / "lib.rs").read_text())}
        for source in set(sources.rglob("*.rs")) - unused:
            needed += [(source.parent / name).resolve() for name in INCLUDED.findall(source.read_text())]
        for target in needed:
            name = target.relative_to(tree) if target.is_relative_to(tree) else None
            # Paths inside inline modules begin elsewhere: only what the repository has counts.
            if name and not target.exists() and (ROOT / name).exists():
                gone.append(f"{manifest.parent.name}: {name}")
    return gone


def main():
    text = TEMPLATE.read_text()
    makefile = re.search(r'const MAKEFILE: &str = r#"(.*?)"#;', text, re.S).group(1)
    for name, value in {"NAME": "Demo", "PACKAGE": "demo", "TARGET": "x86_64-anyos-user"}.items():
        makefile = makefile.replace(f"@{name}@", value)
    commit = subprocess.check_output(["git", "-C", ROOT, "rev-parse", "HEAD"], text=True).strip()
    with tempfile.TemporaryDirectory() as temporary:
        project = Path(temporary).resolve() / "project"
        project.mkdir()
        (project / "Makefile").write_text(makefile)
        # GitHub allows both to everyone, a local repository does not.
        settings = Path(temporary) / "gitconfig"
        settings.write_text("[uploadpack]\nallowFilter = true\nallowAnySHA1InWant = true\n[safe]\ndirectory = *\n")
        environment = os.environ | {"GIT_CONFIG_GLOBAL": str(settings)}
        subprocess.run(["make", "-s", "sdk/commit", f"ANYOS={commit}", f"SOURCES={ROOT.as_uri()}"],
                       cwd=project, env=environment, check=True)
        tree = project / "sdk"
        if (tree / "kernel").exists():
            sys.exit("New apps load the whole repository")
        if gone := sorted(set(missing(tree))):
            sys.exit("Add to libs/app-libraries.txt, apps cannot be built without:\n  " + "\n  ".join(gone))
    print("All libraries of an app are loaded")


if __name__ == "__main__":
    main()
