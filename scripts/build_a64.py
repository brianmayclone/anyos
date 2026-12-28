#!/usr/bin/env python3
"""Build liba64, the ARM64 translator, from pinned sources.

build_a64.py OUTPUT [--ndk BIN | --musl]
OUTPUT receives liba64.a, a64.h and the licenses. BIN is the bin folder of
the tools of build_android_kit.py. With --musl the library is for static programs with
musl and contains its C++ library. Otherwise it is for this Linux host.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import fcntl
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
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

MUSL = ("musl-dev_1.2.5-3_amd64.deb", "https://snapshot.debian.org/file/82a00aa8bda0e4085ed76c344bccf8061f4d8234",
        "fb173bdd7a292097cb6c8b5418b11ea220d35d7a793e90df232a23f8b0d31f6c")
LLVM = ROOT / "third_party/llvm-runtimes"


def unpack_headers(package, target, folder="boost"):
    """The data member of a Debian package, which is an ar archive."""
    data, at = package.read_bytes(), 8
    while at < len(data):
        name, size = data[at:at + 16].decode().strip(" /"), int(data[at + 48:at + 58])
        if name.startswith("data.tar"):
            with tarfile.open(fileobj=io.BytesIO(data[at + 60:at + 60 + size])) as archive:
                wanted = [m for m in archive if m.name.startswith(f"./usr/include/{folder}/") or m.name.endswith("/copyright")]
                archive.extractall(target, wanted, filter="data")
            return
        at += 60 + size + size % 2
    raise RuntimeError(f"no data in {package.name}")


# Threads may still run ARM64 code while the process ends, and need all tables.
ENDLESS = "-fno-c++-static-destructors"


def musl_flags(cache, work):
    """Compiler flags for static programs with musl, for C and in addition for C++."""
    sys.path.insert(0, str(ROOT / "system/mxe"))
    import libraries
    headers, config, kernel = work / "musl", work / "config", work / "kernel"
    unpack_headers(acquire(cache, MUSL), headers, "x86_64-linux-musl")
    config.mkdir()
    (config / "__config_site").write_text(libraries.SITE.replace("MUSL_LIBC 0", "MUSL_LIBC 1"))
    shutil.copyfile(LLVM / "libcxx/vendor/llvm/default_assertion_handler.in", config / "__assertion_handler")
    # The headers of the kernel alone, without those of the C library beside them.
    kernel.mkdir()
    for name, places in (("linux", ["/usr/include/linux"]), ("asm-generic", ["/usr/include/asm-generic"]),
                         ("asm", ["/usr/include/x86_64-linux-gnu/asm", "/usr/include/asm"])):
        place = next((p for p in places if Path(p).is_dir()), None)
        if not place:
            raise RuntimeError("the headers of the Linux kernel are missing")
        (kernel / name).symlink_to(place)
    # Threads may still translate while the process ends. So nothing is destroyed then.
    c = ["--target=x86_64-linux-musl", "-nostdlibinc", "-isystem", f"{headers}/usr/include/x86_64-linux-musl", "-isystem", kernel]
    cxx = [ENDLESS, "-nostdinc++", "-isystem", config, "-isystem", LLVM / "libcxx/include",
           "-isystem", LLVM / "libcxxabi/include"]
    sources = [LLVM / f"libcxx/src/{s}.cpp" for s in libraries.CXX] + [LLVM / f"libcxxabi/src/{s}.cpp" for s in libraries.ABI]
    return c, cxx, sources


def cxx_library(clang, flags, sources, jobs, work):
    """Objects of the C++ library."""
    out = work / "cxx"
    out.mkdir()

    def one(source):
        target = out / (str(source.relative_to(LLVM)).replace("/", "_") + ".o")
        run(clang, *flags, "-std=c++23", "-O2", "-fPIC", "-w", "-DNDEBUG", "-D_LIBCPP_BUILDING_LIBRARY",
            "-D_LIBCXXABI_BUILDING_LIBRARY", "-DLIBCXX_BUILDING_LIBCXXABI", "-DLIBC_NAMESPACE=__llvm_libc_common_utils",
            "-fvisibility=hidden", "-I", LLVM / "libcxx/src", "-I", LLVM / "libc", "-I", LLVM / "libunwind/include",
            "-c", source, "-o", target)
        return target

    with ThreadPoolExecutor(jobs) as pool:
        return list(pool.map(one, sources))


def library(cache, ndk, musl, jobs, work, out):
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
            f'set(CMAKE_CXX_FLAGS_INIT "{ENDLESS}")', f'set(CMAKE_AR "{ar}")', f'set(CMAKE_RANLIB "{ndk}/llvm-ranlib")')) + "\n")
        options.append(f"-DCMAKE_TOOLCHAIN_FILE={toolchain}")
    flags, objects = [ENDLESS] if ndk else [], []
    if musl:
        cxx = os.getenv("MXE_CLANG", "clang")
        c, extra, sources = musl_flags(cache, work)
        flags = [*extra, *c]
        text = lambda values: " ".join(str(v) for v in values)
        toolchain = work / "musl.cmake"
        toolchain.write_text("\n".join((
            "set(CMAKE_SYSTEM_NAME Linux)", "set(CMAKE_SYSTEM_PROCESSOR x86_64)", "set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)",
            f'set(CMAKE_C_COMPILER "{cxx}")', f'set(CMAKE_CXX_COMPILER "{cxx}++")',
            f'set(CMAKE_C_FLAGS_INIT "{text(c)}")', f'set(CMAKE_CXX_FLAGS_INIT "{text(flags)} -include cstdlib")')) + "\n")
        options.append(f"-DCMAKE_TOOLCHAIN_FILE={toolchain}")
        cxx += "++"
        objects = cxx_library(cxx, flags, sources, jobs, work)
    run("cmake", "-S", source, "-B", build, "-G", "Ninja", *options, stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, f"-j{jobs}", "dynarmic", stdout=subprocess.DEVNULL)
    wrapper = work / "a64.o"
    run(cxx, *flags, "-std=c++20", "-O2", "-fPIC", "-fvisibility=hidden", "-Wall", f"-I{LIB}/include", f"-I{source}/src",
        f"-I{source}/externals/mcl/include", f"-isystem{headers}/usr/include", "-c", LIB / "src/a64.cpp", "-o", wrapper)
    # One archive, so that users need not know what is inside.
    script = [f"CREATE {out}/liba64.a", f"ADDMOD {wrapper}", *(f"ADDMOD {o}" for o in objects)]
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
    if musl:
        shutil.copyfile(next((work / "musl").rglob("copyright")), licenses / "musl.txt")


def name(ndk=True, musl=False):
    """Of the cache entry: everything that decides about its content."""
    files = [p for p in LIB.rglob("*") if p.is_file()]
    if musl:
        files += [p for p in LLVM.rglob("*") if p.is_file()]
        files.append(ROOT / "system/mxe/libraries.py")
    command = [os.getenv("MXE_CLANG", "clang")] if musl else [os.getenv("CXX", "c++")]
    if ndk:
        import build_android_kit  # needs this module's neighbours
    compiler = build_android_kit.name() if ndk else subprocess.run([*command, "--version"], check=True, capture_output=True, text=True).stdout
    return ("a64-musl-" if musl else "a64-") + key(Path(__file__), compiler, *sorted(files))


def build_a64(cache, ndk=None, jobs=6, musl=False):
    """The finished folder of the cache. Several checkouts share it."""
    with (cache / "a64.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        return keep(cache, name(ndk, musl), lambda work, out: library(cache, ndk, musl, jobs, work, out))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--ndk", type=Path)
    parser.add_argument("--musl", action="store_true")
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    kept = build_a64(args.cache.resolve(), args.ndk and args.ndk.resolve(), args.jobs, args.musl)
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
