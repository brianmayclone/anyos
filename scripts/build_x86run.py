#!/usr/bin/env python3
"""Build libx86run, the translator for x86 programs on ARM64, from pinned sources.

build_x86run.py OUTPUT
OUTPUT receives libx86run.a for Linux programs, x64start.exe, which the kernel
starts for Windows programs for x64, the headers and the licenses.
"""
import argparse
import fcntl
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tarfile

from build_axe import acquire
from build_axe_tree import keep, key, link, run
from x86run_block import LLVM, LLVM_SOURCE, MUSL, Block

ROOT = Path(__file__).resolve().parents[1]
LIB = ROOT / "libs/libx86run"
VERSION = "2612.1"


def github(project, commit, digest):
    return (f"{project.split('/')[1]}-{commit[:12]}.tar.gz", f"https://codeload.github.com/{project}/tar.gz/{commit}", digest)


# Each archive with its place and the only parts of it that are unpacked. So
# parts with other licenses, such as headers of Wine or Linux, never get here.
SOURCES = (
    (github("FEX-Emu/FEX", "89de358992ff7d14a789010f320d067866d9697d", "0f87b41cea81125f9a803044f741fb4e4cad61f3b71812282cadbdae41b77f2b"), "", (
        "LICENSE", "Data/CMake", "CodeEmitter", "FEXHeaderUtils", "External/SoftFloat-3e", "External/cephes",
        "FEXCore/CMakeLists.txt", "FEXCore/LICENSE", "FEXCore/Scripts", "FEXCore/Source", "FEXCore/include",
        "Source/Common/CPUInfo.cpp", "Source/Common/CPUInfo.h", "Source/Common/HostFeatures.cpp", "Source/Common/HostFeatures.h",
        "Source/Common/X86Features.h", "Source/Common/Linux")),
    (github("fmtlib/fmt", "c07e2aa4b130b4fd359a1c6455a5201b17af01fa", "e0099a9035521b29523915fae2e5f1b38229df896191e4a046f7b0d55a45c7d2"), "External/fmt",
     ("LICENSE", "CMakeLists.txt", "README.md", "ChangeLog.md", "include", "src", "support/cmake")),
    (github("Cyan4973/xxHash", "e626a72bc2321cd320e953a0ccf1584cad60f363", "34e71c085636fbc1726482996d92719d0a16e6a6097970ecf2990a27b3821162"), "External/xxhash",
     ("LICENSE", "xxhash.h", "xxhash.c", "cmake_unofficial")),
    (github("ericniebler/range-v3", "ca1388fb9da8e69314dda222dc7b139ca84e092f", "57a6fca5d60a85b84e8efecc62f0ca064e6b1f89b97b513284fe7f5bd43d49eb"), "External/range-v3", ("LICENSE.txt", "include")),
    (github("martinus/unordered_dense", "3234af2c03549bc85656bfd3a86993bf1cd8aef1", "aa68d77ef88475db710bf647017f5ccb13ceec6f55f3defa37e995b043eb990b"), "External/unordered_dense",
     ("LICENSE", "CMakeLists.txt", "cmake", "include")),
)
LICENSES = {
    "fex.txt": "LICENSE", "cephes.txt": "External/cephes/LICENSE", "softfloat.txt": "External/SoftFloat-3e/src/f128_add.c",
    "fmt.txt": "External/fmt/LICENSE", "xxhash.txt": "External/xxhash/LICENSE", "range-v3.txt": "External/range-v3/LICENSE.txt",
    "unordered_dense.txt": "External/unordered_dense/LICENSE",
}


def unpack(archive, target, parts):
    target.mkdir(parents=True, exist_ok=True)
    found = set()

    def wanted(member, path):
        name = PurePosixPath(*PurePosixPath(member.name).parts[1:])
        part = next((p for p in parts if name.is_relative_to(p)), None)
        if part is None or member.isdir():
            return None
        found.add(part)
        return tarfile.data_filter(member.replace(name=str(name)), path)

    with tarfile.open(archive) as members:
        members.extractall(target, filter=wanted)
    if missing := set(parts) - found:
        raise RuntimeError(f"{archive.name} lacks {', '.join(sorted(missing))}")


def notice(source):
    """The license itself, or the first comment of a source that carries it."""
    text = source.read_text(encoding="utf-8")
    if source.suffix != ".c":
        return text
    return text[text.index("/*"):text.index("*/") + 2] + "\n"


def windows(clang, work, out):
    """The program that runs x64 programs. It has no imports and no DLL."""
    objects = []
    for part in ("loader/block.S", "loader/loader.c", "loader/windows.c", "loader/pieces.c", "windows/start.c", "windows/threads.c", "windows/memory.c"):
        objects.append(work / (part.replace("/", "-") + ".obj"))
        run(clang, "--target=aarch64-pc-windows-msvc", "-O2", "-Wall", "-Wextra", "-Werror", "-ffreestanding", "-fno-builtin",
            "-fno-stack-protector", "-I", LIB / "include", "-I", out, "-c", LIB / part, "-o", objects[-1])
    # Above the addresses that programs for x64 ask for.
    run(os.getenv("LLD_LINK", "lld-link"), "/nologo", "/machine:arm64", "/nodefaultlib", "/subsystem:console", "/entry:x64Start",
        "/base:0x7ffd00000000", "/dynamicbase", "/timestamp:0", f"/out:{out / 'x64start.exe'}", *objects)


def library(cache, jobs, work, out):
    source, build = work / "source", work / "build"
    for spec, place, parts in SOURCES:
        unpack(acquire(cache, spec), source / place, parts)
    run("git", "-C", source, "apply", LIB / "fex.patch")
    block = Block(work, acquire(cache, MUSL), acquire(cache, LLVM_SOURCE), jobs)
    clang = os.getenv("CC", "clang")
    run("cmake", "-S", LIB, "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release", f"-DCMAKE_C_COMPILER={clang}",
        f"-DCMAKE_CXX_COMPILER={clang}++", f"-DFEX={source}", f"-DVERSION={VERSION}", *block.cmake(), stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, f"-j{jobs}", "x86run", stdout=subprocess.DEVNULL)
    block.link(sorted((build / "CMakeFiles").glob("*.dir/**/*.o")), sorted(build.rglob("*.a")), out / "x86run.elf")
    loader = []
    for part in ("block.S", "loader.c", "linux.c"):
        loader.append(work / f"{part}.o")
        run(clang, "-O2", "-fPIC", "-Wall", "-Wextra", "-Werror", "-I", LIB / "include", "-I", out, "-c", LIB / "loader" / part, "-o", loader[-1])
    run("ar", "rcs", out / "libx86run.a", *loader)
    windows(clang, work, out)
    for header in (LIB / "include").glob("*.h"):
        shutil.copyfile(header, out / header.name)
    (out / "licenses").mkdir()
    for name, path in LICENSES.items():
        (out / "licenses" / name).write_text(notice(source / path), encoding="utf-8")
    shutil.copyfile(LLVM / "LICENSE.TXT", out / "licenses/llvm.txt")
    shutil.copyfile(block.license, out / "licenses/musl.txt")


def build_x86run(cache, jobs=6):
    """The finished folder of the cache. Several checkouts share it."""
    compiler = subprocess.run([os.getenv("CC", "clang"), "--version"], check=True, capture_output=True, text=True).stdout
    name = "x86run-" + key(Path(__file__), ROOT / "scripts/x86run_block.py", compiler, *sorted(p for p in LIB.rglob("*") if p.is_file()))
    with (cache / "x86run.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        return keep(cache, name, lambda work, out: library(cache, jobs, work, out))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    if os.uname().machine != "aarch64":
        parser.error("this library is only for ARM64")
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    kept = build_x86run(args.cache.resolve(), args.jobs)
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
