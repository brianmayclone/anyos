#!/usr/bin/env python3
"""Build liba64, the ARM64 translator, from pinned sources.

build_a64.py OUTPUT [--ndk BIN]
OUTPUT receives liba64.a, a64.h and the licenses. BIN is the bin folder of
an Android NDK toolchain. Without it the library is for this Linux host.
"""
import argparse
import fcntl
import io
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

from build_axe import acquire
from build_axe_tree import keep, key, link, run

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "libs/liba64"
DYNARMIC = ("https://github.com/azahar-emu/dynarmic", "a46601580d5512d324104f985b5f0209dc980ddc")
EXTERNALS = ("fmt", "mcl", "robin-map", "xbyak", "zycore", "zydis")
# Only headers are used.
BOOST = ("libboost1.88-dev_1.88.0-1_amd64.deb", "https://snapshot.debian.org/file/23a1c872ee70f5f85c408f1525601b9db5327929",
         "4f9599afe8039a130320325e6bcb41b135f3c607ab678c643ae1ef29f411cada")


def unpack_headers(package, target):
    """The data member of a Debian package, which is an ar archive."""
    data, at = package.read_bytes(), 8
    while at < len(data):
        name, size = data[at:at + 16].decode().strip(" /"), int(data[at + 48:at + 58])
        if name.startswith("data.tar"):
            with tarfile.open(fileobj=io.BytesIO(data[at + 60:at + 60 + size])) as archive:
                wanted = [m for m in archive if m.name.startswith("./usr/include/boost/") or m.name.endswith("/copyright")]
                archive.extractall(target, wanted, filter="data")
            return
        at += 60 + size + size % 2
    raise RuntimeError(f"no data in {package.name}")


def library(cache, ndk, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no liba64 build")
    source, build, headers = work / "dynarmic", work / "build", work / "boost"
    unpack_headers(acquire(cache, BOOST), headers)
    run("git", "init", "-q", source)
    run("git", "-C", source, "fetch", "-q", "--depth=1", *DYNARMIC)
    run("git", "-C", source, "checkout", "-q", "--detach", DYNARMIC[1])
    # The commit names the exact commit of each of these.
    run("git", "-C", source, "submodule", "update", "-q", "--init", "--depth=1", "--jobs=6",
        *(f"externals/{name}" for name in EXTERNALS))
    run("git", "-C", source, "apply", LIB / "dynarmic.patch")
    options = ["-DCMAKE_BUILD_TYPE=Release", "-DCMAKE_POSITION_INDEPENDENT_CODE=ON", "-DCMAKE_CXX_VISIBILITY_PRESET=hidden",
               "-DDYNARMIC_FRONTENDS=A64", "-DDYNARMIC_TESTS=OFF", "-DDYNARMIC_USE_LLVM=OFF", "-DDYNARMIC_WARNINGS_AS_ERRORS=OFF",
               "-DDYNARMIC_USE_BUNDLED_EXTERNALS=ON", "-DDYNARMIC_USE_PRECOMPILED_HEADERS=OFF",
               f"-DBoost_INCLUDE_DIR={headers}/usr/include"]
    cxx, ar = os.getenv("CXX", "c++"), "ar"
    if ndk:
        cxx, ar = ndk / "x86_64-linux-android34-clang++", ndk / "llvm-ar"
        toolchain = work / "android.cmake"
        toolchain.write_text("\n".join((
            "set(CMAKE_SYSTEM_NAME Android)", "set(CMAKE_SYSTEM_VERSION 1)", "set(CMAKE_SYSTEM_PROCESSOR x86_64)",
            f'set(CMAKE_C_COMPILER "{ndk}/x86_64-linux-android34-clang")', f'set(CMAKE_CXX_COMPILER "{cxx}")',
            f'set(CMAKE_AR "{ar}")', f'set(CMAKE_RANLIB "{ndk}/llvm-ranlib")')) + "\n")
        options.append(f"-DCMAKE_TOOLCHAIN_FILE={toolchain}")
    run("cmake", "-S", source, "-B", build, "-G", "Ninja", *options, stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, f"-j{jobs}", "dynarmic", stdout=subprocess.DEVNULL)
    wrapper = work / "a64.o"
    run(cxx, "-std=c++20", "-O2", "-fPIC", "-fvisibility=hidden", "-Wall", f"-I{LIB}/include", f"-I{source}/src",
        f"-I{source}/externals/mcl/include", f"-isystem{headers}/usr/include", "-c", LIB / "src/a64.cpp", "-o", wrapper)
    # One archive, so that users need not know what is inside.
    script = [f"CREATE {out}/liba64.a", f"ADDMOD {wrapper}"]
    script += [f"ADDLIB {path}" for path in sorted(build.rglob("*.a"))] + ["SAVE", "END"]
    run(ar, "-M", input="\n".join(script) + "\n", text=True)
    shutil.copyfile(LIB / "include/a64.h", out / "a64.h")
    licenses = out / "licenses"
    licenses.mkdir()
    for name in ("", *(f"externals/{n}" for n in EXTERNALS)):
        found = [p for p in sorted((source / name).iterdir()) if p.name.upper().startswith(("LICENSE", "COPYRIGHT"))]
        if not found:
            raise RuntimeError(f"no license in {name or 'dynarmic'}")
        shutil.copyfile(found[0], licenses / f"{Path(name).name or 'dynarmic'}.txt")
    shutil.copyfile(next(headers.rglob("copyright")), licenses / "boost.txt")


def name(ndk=True):
    """Of the cache entry: everything that decides about its content."""
    compiler = "ndk" if ndk else subprocess.run([os.getenv("CXX", "c++"), "--version"], check=True, capture_output=True, text=True).stdout
    return "a64-" + key(Path(__file__), compiler, *sorted(p for p in LIB.rglob("*") if p.is_file()))


def build_a64(cache, ndk=None, jobs=6):
    """The finished folder of the cache. Several checkouts share it."""
    with (cache / "a64.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        return keep(cache, name(ndk), lambda work, out: library(cache, ndk, jobs, work, out))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--ndk", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    kept = build_a64(args.cache.resolve(), args.ndk and args.ndk.resolve(), args.jobs)
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
