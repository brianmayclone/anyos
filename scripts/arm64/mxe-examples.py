#!/usr/bin/env python3
"""Build SDK-free ARM64 Mach-O examples against a local MXE framework tree.

Run each file with mxe-host and MXE_ROOT pointing to the same tree.
Each example exits 0 on success.
AppKit checks window state and closes automatically. Visible output needs
the desktop connection provided by anyOS.
"""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

repo = Path(__file__).resolve().parents[2]
os.environ["MXE_ARCH"] = "arm64"
sys.dont_write_bytecode = True
sys.path.insert(0, str(repo / "system/mxe"))
import libraries


def build(root, out, work, extra, metal):
    builder = libraries.Builder(repo / "third_party/llvm-runtimes", work, root, jobs=1)
    (work / "CoreFoundation").symlink_to(builder.cf / "include", target_is_directory=True)
    system = [*builder.system, f"-ffile-prefix-map={Path.home()}=/src"]
    flags = [*system, "-DDEPLOYMENT_RUNTIME_SWIFT=0", "-I", work,
             "-fobjc-runtime=macosx-11", "-fobjc-arc", "-fblocks", "-fconstant-cfstrings"]
    frameworks = root / "System/Library/Frameworks"
    out.mkdir(parents=True, exist_ok=True)
    with builder.pool:
        for name in ("pages-arm64", *extra):
            objects = builder.objects("examples", [repo / "tests/mxe" / f"{name}.c"], system)
            libraries.run("ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                          "11.0", "11.0", "-syslibroot", root, *objects, builder.libsystem(objects),
                          "-o", out / name)
        examples = [("foundation-arm64", ["Foundation"]), ("appkit-arm64", ["AppKit", "Foundation"])]
        if metal:
            examples += [("pipelines", ["Metal", "Foundation"]),
                         ("metal-events-arm64", ["Metal", "Foundation"]),
                         ("metal-features-arm64", ["Metal", "Foundation"]),
                         ("metal-formats-arm64", ["Metal", "Foundation"]),
                         ("metal", ["Metal", "CoreVideo", "Foundation", "CoreFoundation"]),
                         ("metal-layer-arm64", ["Metal", "QuartzCore", "IOSurface", "AppKit", "Foundation"])]
            bitcode = work / "shaders.bc"
            # llvm-as records its input filename in the generated bitcode.
            subprocess.run(["llvm-as", "tests/mxe/metal/shaders.ll", "-o", bitcode.resolve()],
                           cwd=repo, check=True)
            libraries.run(sys.executable, "-B", repo / "tests/mxe/metal/library.py", bitcode, out / "demo.metallib")
        for name, uses in examples:
            source = repo / "tests/mxe" / f"{name}.m"
            objects = builder.objects("examples", [source], flags)
            libs = [frameworks / f"{lib}.framework" / lib for lib in uses]
            libs.append(root / "usr/lib/libobjc.A.dylib")
            for lib in libs:
                if not lib.is_file():
                    raise SystemExit(f"Missing MXE library: {lib}")
            stub = builder.libsystem(objects, libs)
            libraries.run("ld64.lld", "-arch", "arm64", "-platform_version", "macos",
                          "11.0", "11.0", "-syslibroot", root, *objects, *libs, stub,
                          "-o", out / name)
            print(out / name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--emit", required=True, type=Path)
    parser.add_argument("--check-libsystem", type=Path, metavar="HOST",
                        help="also build and run the native libSystem tests with mxe-host on Linux")
    parser.add_argument("--metal", action="store_true", help="include Metal compute and rendering tests")
    args = parser.parse_args()
    extra = ("formatted-arm64", "stack-arm64", "ioctl-arm64", "zones", "faults", "more") if args.check_libsystem else ()
    with tempfile.TemporaryDirectory() as work:
        build(args.root.resolve(), args.emit.resolve(), Path(work), extra, args.metal)
    failed = []
    for name in extra:
        try:
            subprocess.run([args.check_libsystem.resolve(), args.emit.resolve() / name],
                           env=dict(os.environ, MXE_ROOT=str(args.root.resolve())), timeout=30, check=True)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
            print(error, file=sys.stderr)
            failed.append(name)
    if failed:
        sys.exit("Failed: " + ", ".join(failed))
