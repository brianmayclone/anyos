#!/usr/bin/env python3
"""Build the way to a graphics card for macOS programs: Venus from Mesa, for the static program mxe-host.

build_mxe_venus.py OUTPUT
OUTPUT receives libvenus.a and its license. Venus hands Vulkan to the kernel of
anyOS, see docs/graphics-api.md. The changes to Mesa are those of LXE. The
library shows a single name, mxe_venus_proc, because libmesa.a contains another
version of Mesa.
"""
import argparse
import fcntl
import os
from pathlib import Path
import shutil
import subprocess

from build_a64 import LLVM as RUNTIMES, musl_flags
from build_axe import acquire
from build_axe_lavapipe import DRM, VENUS_MESA, tools, unpack
from build_axe_tree import keep, key, link, run
from build_lxe_vulkan import SOURCES, mesa
from build_mxe_mesa import CLANG, stay_apart

PATCHES = ("venus", "wake", "lost", "commands", "rings")
ENTRY = "vk_icdGetInstanceProcAddr"
PARTS = ("intel", "radeon", "amdgpu", "nouveau", "vmwgfx", "freedreno", "etnaviv", "vc4", "man-pages", "cairo-tests", "valgrind")


def names(part, *which):
    return [x for x in subprocess.run(["nm", *which, part], check=True, capture_output=True, text=True).stdout.split("\n") if x]


def library(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no Venus for MXE")
    env = tools(work)
    source = work / "mesa"
    unpack(acquire(cache, VENUS_MESA), source)
    unpack(acquire(cache, DRM), work / "drm")
    for patch in PATCHES:
        run("patch", "-s", "--fuzz=0", "-p1", "-d", source, "-i", SOURCES / f"{patch}.patch")
    shutil.copy(SOURCES / "vn_renderer_lxe.c", source / "src/virtio/vulkan")
    stay_apart(source / "src/virtio/vulkan/meson.build")
    c, extra, _ = musl_flags(cache, work)
    quoted = lambda values: "[" + ", ".join(f"'{v}'" for v in values) + "]"
    packages, finder, cross = work / "pkgconfig", work / "pkg-config", work / "cross.ini"
    packages.mkdir()  # only what this build made, no library of this computer
    finder.write_text(f"#!/bin/sh\nPKG_CONFIG_LIBDIR='{packages}' PKG_CONFIG_PATH= exec {shutil.which('pkg-config')} \"$@\"\n")
    finder.chmod(0o755)
    paths = f"-ffile-prefix-map={work}=/src"
    # Venus reads structures through their common head, which the rules of C do not allow.
    cross.write_text(f"""[binaries]
c = '{CLANG}'
cpp = '{CLANG}++'
ar = 'ar'
strip = 'strip'
pkg-config = '{finder}'
[built-in options]
c_args = {quoted([*c, paths, '-DANYOS_ONLY_A_CARD', '-Wno-everything', '-fno-strict-aliasing'])}
cpp_args = {quoted([*extra, *c, paths, '-Wno-everything'])}
[host_machine]
system = 'linux'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
[properties]
skip_sanity_check = true
""")
    build = work / "build"
    mesa(env, "meson", "setup", work / "drm-build", work / "drm", f"--cross-file={cross}", "--buildtype=release", "--default-library=static",
         f"--prefix={work}/drm-out", "--libdir=lib", *(f"-D{name}=disabled" for name in PARTS), "-Dtests=false")
    mesa(env, "ninja", "-C", work / "drm-build", "install")
    shutil.copyfile(work / "drm-out/lib/pkgconfig/libdrm.pc", packages / "libdrm.pc")
    mesa(env, "meson", "setup", build, source, f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "-Db_staticpic=true",
         "--default-library=static", "--wrap-mode=nofallback", "-Dplatforms=", "-Dgallium-drivers=", "-Dvulkan-drivers=virtio", "-Dbuild-tests=false",
         "-Dvideo-codecs=", *(f"-D{name}=disabled" for name in ("llvm", "glx", "egl", "gbm", "gles1", "gles2", "zstd", "zlib", "xmlconfig", "expat",
                                                              "shader-cache", "libunwind", "valgrind", "lmsensors")))
    driver = "src/virtio/vulkan/libvulkan_virtio.a"
    mesa(env, "ninja", "-C", build, f"-j{jobs}", driver)
    # Everything in one part, whose names nobody else sees.
    others = [a for a in sorted(build.rglob("*.a")) if a != build / driver]
    whole = work / "venus.o"
    # Groups of C++ would be taken for those of others, although nobody else sees what is in them.
    run("ld.lld", "-r", "--force-group-allocation", "-o", whole, "--whole-archive", build / driver, "--no-whole-archive", "--start-group", *others, work / "drm-out/lib/libdrm.a", "--end-group")
    # Mesa asks for these functions by weak names and does without them. The other version has them, but they do not fit.
    absent = [line.split()[-1] for line in names(whole, "--undefined-only") if line.split()[0] == "w"]
    (work / "renamed").write_text("".join(f"{n} mxe_absent_{n}\n" for n in absent) + f"{ENTRY} mxe_venus_proc\n")
    run("objcopy", f"--redefine-syms={work}/renamed", whole)
    run("objcopy", "--keep-global-symbol=mxe_venus_proc", "--strip-debug", whole)
    if [line.split()[-1] for line in names(whole, "--defined-only", "--extern-only")] != ["mxe_venus_proc"]:
        raise RuntimeError("Mesa names the entry of its driver in another way")
    run("ar", "crs", out / "libvenus.a", whole)
    (out / "licenses").mkdir()
    shutil.copyfile(source / "docs/license.rst", out / "licenses/mesa-venus.txt")


def name():
    """Of the cache entry: everything that decides about its content."""
    version = subprocess.run([CLANG, "--version"], check=True, capture_output=True, text=True).stdout
    return "venus-musl-" + key(Path(__file__), version, VENUS_MESA[2], DRM[2], *(SOURCES / f"{p}.patch" for p in PATCHES),
                               SOURCES / "vn_renderer_lxe.c", *sorted(p for p in RUNTIMES.rglob("*") if p.is_file()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with (cache / "venus-musl.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        kept = keep(cache, name(), lambda work, out: library(cache, args.jobs, work, out))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
