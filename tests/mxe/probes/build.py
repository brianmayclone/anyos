#!/usr/bin/env python3
"""Build only the opt-in ARM64 Metal probes. Treat the MXE tree as read-only."""
import argparse
import os
from pathlib import Path
import sys
import tempfile

repo = Path(__file__).resolve().parents[3]
os.environ["MXE_ARCH"] = "arm64"
sys.dont_write_bytecode = True
sys.path.insert(0, str(repo / "system/mxe"))
import libraries


def build(root, out, work):
    b = libraries.Builder(repo / "third_party/llvm-runtimes", work, root, jobs=1)
    (work / "CoreFoundation").symlink_to(b.cf / "include", target_is_directory=True)
    flags = [*b.system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", work,
             "-fobjc-runtime=macosx-11", "-fobjc-arc", "-fblocks", "-fconstant-cfstrings"]
    libs = [root / f"System/Library/Frameworks/{n}.framework/{n}" for n in ("Metal", "Foundation")]
    libs.append(root / "usr/lib/libobjc.A.dylib")
    out.mkdir(parents=True, exist_ok=True)
    with b.pool:
        name = "metal-probes-arm64"
        objects = b.objects("probes", [Path(__file__).with_name(name + ".m").resolve()], flags)
        libraries.run("ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                      "11.0", "11.0", "-syslibroot", root, *objects, *libs,
                      b.libsystem(objects, libs), "-o", out / name)
        print(out / name)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--root", required=True, type=Path)
    cli.add_argument("--emit", required=True, type=Path)
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as work:
        build(args.root.resolve(), args.emit.resolve(), Path(work))
