#!/usr/bin/env python3
"""Build a reproducible update payload. The publisher separately signs its manifest."""

import argparse
import hashlib
from contextlib import nullcontext
from pathlib import Path
import re


# Packaging may be run independently against an older staging directory.
RETIRED_BUNDLES = {"ASL Manager.app", "ASL Console.app", "Installer.app", "VM Manager.app", "anyOS Code.app"}
RETIRED_PROGRAMS = {"aslctl", "asld", "aslconsoled", "aslfsd", "aslnetd", "aslobsd"}


def package(root, kernel, dest, version, *, manifest_only=False):
    if not re.fullmatch(
        r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version
    ):
        raise ValueError("Invalid version")
    files = []
    for tree in ("Applications", "Libraries", "System"):
        for path in (root / tree).rglob("*"):
            rel = path.relative_to(root)
            if tree == "Applications" and rel.parts[1] in RETIRED_BUNDLES:
                continue
            if rel.parent == Path("System/bin") and rel.name in RETIRED_PROGRAMS:
                continue
            if (
                path.is_symlink()
                or not path.is_file()
                or any(p.startswith(".") for p in rel.parts)
            ):
                continue
            if tree == "System" and rel.parts[1] in {
                "etc",
                "users",
                "settings",
                "var",
                "sysdb",
                "env",
                "krnl64",
                "kernel.bin",
            }:
                continue
            if tree == "Libraries" and rel.parts[1] == "sources":
                continue
            name = "/" + rel.as_posix()
            if (
                not name.isascii()
                or not name.isprintable()
                or len(name) > 232
                or "\\" in name
            ):
                raise ValueError(f"Unrepresentable path {name!r}")
            files.append((name, path))
    files.sort()
    files.append(("/System/krnl64", kernel))
    dest.mkdir(exist_ok=True, parents=True)
    records = []
    names = set()
    payload = nullcontext(None) if manifest_only else (dest / "anyos-x86_64.payload").open("wb")
    size = 0
    with payload as target:
        for name, path in files:
            if name.lower() in names:
                raise ValueError(f"Case collision for {name}")
            names.add(name.lower())
            content = path.read_bytes()
            records.append(
                f"{hashlib.sha256(content).hexdigest()}\t{len(content)}\t{name}\n"
            )
            size += len(content)
            if target is not None:
                target.write(content)
    if size > 2**31 - 1 or not kernel.stat().st_size:
        raise ValueError("Invalid payload size or missing kernel")
    header = f"ANYOS-1\tx86_64\t{version}\t{size}\n"
    if len(files) > 8192:
        raise ValueError("Too many files for the system updater")
    manifest = "update.manifest" if manifest_only else "anyos-x86_64.manifest"
    (dest / manifest).write_bytes(
        (header + "".join(records)).encode("ascii")
    )
    print(f"Packaged {len(files)} files ({size} bytes) for anyOS {version}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "kernel", "dest"):
        parser.add_argument(name, type=Path)
    parser.add_argument("version")
    package(**vars(parser.parse_args()))
