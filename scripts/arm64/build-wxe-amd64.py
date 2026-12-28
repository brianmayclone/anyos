#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build the Windows system DLLs for x64 programs under the translator.

  scripts/arm64/build-wxe-amd64.py OUTPUT

They have the same sources and routes as on x86-64. The library itself is built
for x86-64 only for the output of its build script. OUTPUT gets one flat folder.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CORE = ROOT / "libs/libwxecore"


def cargo(*args, **env):
    return subprocess.run(["cargo", *map(str, args)], cwd=ROOT, env={**os.environ, **env}, check=True,
                          stdout=subprocess.PIPE, text=True).stdout


def parts(target, jobs):
    """The folder with everything that the build script linked and assembled."""
    lines = cargo("build", "--release", "-j", jobs, "-p", "libwxecore", "--target", "x86_64-anyos-user.json",
                  "--target-dir", target, "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
                  "--message-format=json-render-diagnostics", RUSTFLAGS="-Awarnings").splitlines()
    found = [m["out_dir"] for m in map(json.loads, lines)
             if m.get("reason") == "build-script-executed" and "libwxecore" in m["package_id"]]
    if len(found) != 1:
        raise SystemExit("the build script of libwxecore did not run")
    return Path(found[0])


def names():
    """The list of rootfs.rs, which x86-64 installs."""
    text = (CORE / "src/rootfs.rs").read_text()
    return re.findall(r'"([^"]+)"', re.search(r"const BASE_DLLS: &\[&str\] = &\[(.*?)\n\];", text, re.S)[1])


def imports(path):
    text = subprocess.run(["llvm-readobj", "--coff-imports", path], check=True, stdout=subprocess.PIPE, text=True).stdout
    return {name.lower() for name in re.findall(r"^  Name: (\S+)", text, re.M)}


def check(folder):
    """Every file is for x64, and no import leaves the folder."""
    files = {path.name.lower(): path for path in folder.iterdir()}
    for name, path in files.items():
        data = path.read_bytes()
        at = struct.unpack_from("<I", data, 60)[0]
        if data[at:at + 4] != b"PE\0\0" or struct.unpack_from("<H", data, at + 4)[0] != 0x8664:
            raise SystemExit(f"{name} is not for x64")
        if missing := imports(path) - files.keys():
            raise SystemExit(f"{name} needs {', '.join(sorted(missing))}")
    return len(files)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("output", type=Path)
    parser.add_argument("--jobs", default="4")
    options = parser.parse_args()
    target = ROOT / "build/arm64/wxe-amd64"
    built = parts(target, options.jobs)
    cargo("build", "--release", "--manifest-path", CORE / "amd64/Cargo.toml", "--target-dir", target / "generator",
          WXE_AMD64_PARTS=str(built))
    output = options.output.resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent, prefix="amd64-") as work:
        new = Path(work) / "set"
        new.mkdir()
        subprocess.run([target / "generator/release/wxe-amd64-set", built, new, *names()], check=True)
        count = check(new)
        if output.exists():
            shutil.rmtree(output)
        new.rename(output)
    print(f"{count} DLLs for x64 in {options.output}")


if __name__ == "__main__":
    main()
