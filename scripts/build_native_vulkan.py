#!/usr/bin/env python3
"""Build libvulkan.so, the Vulkan library of native programs, see docs/graphics-api.md.

build_native_vulkan.py OUTPUT
OUTPUT receives libvulkan.so and the license. It is the same driver as that of
Linux programs, Venus from Mesa. Instead of a C library it contains
libs/libvulkan/runtime.c and the text functions of libc64.
"""
import argparse
import fcntl
import os
from pathlib import Path
import shutil

from build_axe_tree import keep, key, link, run
from build_lxe_vulkan import CLANG, PATCHES, SOURCES, WIDTHS, debian, driver, mesa

ROOT = Path(__file__).resolve().parents[1]
OWN = ROOT / "libs/libvulkan"
LIBC = ROOT / "libs/libc64"
# The kernel loads both libraries the same way.
LAYOUT = ROOT / "libs/libvideo/provider.ld"
TEXT = ("ctype.c", "math.c", "stdio.c", "stdlib.c", "string.c", "wchar.c")
CODE = ("-O2", "-fPIC", "-ffunction-sections", "-fdata-sections", "-fno-stack-protector", "-mno-red-zone", "-fno-asynchronous-unwind-tables")


def library(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no Vulkan library for native programs")
    env = driver(cache, work)
    run("patch", "-s", "--fuzz=0", "-p1", "-d", work / "mesa", "-i", OWN / "window.patch")
    root = work / "debian"
    debian(cache, root, WIDTHS[0])
    quoted = lambda values: "[" + ", ".join(f"'{v}'" for v in values) + "]"
    target = [f"--sysroot={root}", "--target=x86_64-linux-gnu"]
    flags = [f"-ffile-prefix-map={work}=/src", "-Wno-everything", "-fno-strict-aliasing", "-U_FORTIFY_SOURCE", "-D_GNU_SOURCE", f"-I{OWN}", *CODE[2:]]
    cross = work / "cross.ini"
    # A system that Mesa does not know gets no parts for displays of Linux.
    cross.write_text(f"""[binaries]
c = {quoted([CLANG, *target])}
cpp = {quoted([f'{CLANG}++', *target])}
ar = 'ar'
strip = 'strip'
pkg-config = 'pkg-config'
[built-in options]
c_args = {quoted(flags)}
[properties]
sys_root = '{root}'
pkg_config_libdir = '{work}/none'
[host_machine]
system = 'anyos'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
""")
    build = work / "build"
    # The driver stays without a C library here, so names are missing at first.
    mesa(env, "meson", "setup", build, work / "mesa", f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true",
         "-Db_lundef=false", "--wrap-mode=nofallback", "-Dplatforms=", "-Dgallium-drivers=", "-Dvulkan-drivers=virtio",
         "-Dbuild-tests=false", "-Dvideo-codecs=",
         *(f"-D{part}=disabled" for part in ("llvm", "glx", "egl", "gbm", "gles1", "gles2", "libunwind", "valgrind", "lmsensors",
                                             "zstd", "zlib", "expat", "xmlconfig", "shader-cache")))
    mesa(env, "ninja", "-C", build, f"-j{jobs}", "src/virtio/vulkan/libvulkan_virtio.so")
    objects = sorted((build / "src/virtio/vulkan").rglob("*.o"))
    archives = sorted(build.rglob("*.a"))
    # Its tables name functions of these weakly, which alone does not fetch them.
    whole = [a for a in archives if a.is_relative_to(build / "src/vulkan") and a.parent.name in ("runtime", "wsi")]

    own = work / "own"
    own.mkdir()
    run(CLANG, *target, *CODE, "-D_GNU_SOURCE", "-ffreestanding", "-fno-builtin", "-c", OWN / "runtime.c", "-o", own / "runtime.o")
    for name in TEXT:
        run(CLANG, "--target=x86_64-unknown-none-elf", *CODE, "-w", "-ffreestanding", "-fno-builtin", "-nostdinc",
            "-I", LIBC / "include", "-c", LIBC / "src" / name, "-o", own / f"{name}.o")
    # The first definition of a name counts, so those of the runtime replace libc64's.
    run("ld.lld", "-shared", "-T", LAYOUT, "-Bsymbolic", "--gc-sections", "--hash-style=sysv", "--no-undefined", "-z", "muldefs",
        "-z", "max-page-size=4096", "-z", "noseparate-code", "-z", "norelro", "--strip-all", f"--version-script={OWN / 'library.map'}",
        own / "runtime.o", *objects, "--whole-archive", *whole, "--no-whole-archive", "--start-group", *(a for a in archives if a not in whole), "--end-group", *(own / f"{name}.o" for name in TEXT),
        "-o", out / "libvulkan.so")
    shutil.copyfile(work / "mesa/docs/license.rst", out / "mesa.txt")


def name():
    """Of the cache entry: everything that decides about its content."""
    files = [*(SOURCES / f"{patch}.patch" for patch in PATCHES), SOURCES / "vn_renderer_lxe.c", SOURCES / "packages.json",
             ROOT / "scripts/build_lxe_vulkan.py", ROOT / "scripts/build_axe_lavapipe.py", LAYOUT, *OWN.iterdir(),
             *(LIBC / "src" / name for name in TEXT), *(LIBC / "include").rglob("*.h")]
    return "native-vulkan-" + key(Path(__file__), *sorted(files))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with (cache / "native-vulkan.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        kept = keep(cache, name(), lambda work, out: library(cache, args.jobs, work, out), name())
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
