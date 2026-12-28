#!/usr/bin/env python3
"""The tools that compile AXE's own libraries for Android: the compiler, headers
and libraries for linking of the Android sources, laid out like Google's NDK.

build_android_kit.py DEST    from the places that build_android.py names

KIT/bin has x86_64-linux-android34-clang and -clang++, llvm-ar, llvm-ranlib and
llvm-strip. Libraries built with it contain a part of LLVM's libc++, libunwind
and compiler-rt, see licenses/.
"""
import inspect
import os
from pathlib import Path
import shutil
import sys

import build_android as android
import build_axe_tree as axe

CLANG = "prebuilts/clang/host/linux-x86/clang-r510928"
TRIPLE = "x86_64-linux-android"
PROGRAMS = ("clang-18", "lld", "llvm-ar", "llvm-objcopy")
LINKS = {"clang": "clang-18", "clang++": "clang-18", "ld.lld": "lld", "llvm-ranlib": "llvm-ar", "llvm-strip": "llvm-objcopy"}


def name():
    return "android-kit-" + axe.key(android.RELEASE, CLANG, *PROGRAMS, *LINKS.items(), inspect.getsource(assemble))


def assemble(source, output, kit):
    clang, soong = source / CLANG, output.parents[2] / "soong"
    binaries = kit / "bin"
    binaries.mkdir(parents=True)
    for program in PROGRAMS:
        shutil.copy2(clang / "bin" / program, binaries / program)
    for link, program in LINKS.items():
        (binaries / link).symlink_to(program)
    for link, program in (("clang", "clang"), ("clang++", "clang++")):
        wrapper = binaries / f"{TRIPLE}34-{link}"
        wrapper.write_text(f'#!/bin/sh\nhere=$(dirname "$(readlink -f "$0")")\nexec "$here/{program}" --target={TRIPLE}34 --sysroot="$here/../sysroot" "$@"\n')
        wrapper.chmod(0o755)
    # What the compiler itself needs
    for library in ("lib/x86_64-unknown-linux-gnu/libc++.so", "lib/libxml2.so.2"):
        (kit / library).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(clang / library, kit / library)
    own = "lib/clang/18"
    shutil.copytree(clang / own / "include", kit / own / "include")
    runtime = kit / own / "lib/linux"
    (runtime / "x86_64").mkdir(parents=True)
    shutil.copy2(clang / "runtimes_ndk_cxx/libclang_rt.builtins-x86_64-android.a", runtime)
    shutil.copy2(clang / "runtimes_ndk_cxx/x86_64/libunwind.a", runtime / "x86_64")

    root = kit / "sysroot/usr"
    shutil.copytree(soong / "ndk/sysroot/usr/include", root / "include", ignore=lambda at, names: [
        n for n in names if n.endswith("-linux-android") or n.endswith("-linux-androideabi") if n != TRIPLE])
    libraries = root / "lib" / TRIPLE
    shutil.copytree(soong / "ndk/sysroot/usr/lib" / TRIPLE / "34", libraries / "34")
    shutil.copy2(soong / "ndk/sysroot/usr/lib" / TRIPLE / "current/crtbegin_static.o", libraries / "34")
    for library in ("libc", "libm"):
        found, = (soong / f".intermediates/bionic/{library}/{library}/android_x86_64_static").glob(f"*/{library}.a")
        shutil.copy2(found, libraries / found.name)
    # Its functions only fail, but whoever looks for them has to find them: LLVM does.
    shutil.copy2(soong / ".intermediates/bionic/libdl/libdl/android_x86_64_static/libdl.a", libraries)
    cxx = clang / "android_libc++/ndk/x86_64"
    shutil.copytree(clang / "include/c++/v1", root / "include/c++/v1")
    shutil.copytree(cxx / "include/c++/v1", root / "include/c++/v1", dirs_exist_ok=True)  # its settings for Android
    for library in ("libc++_static.a", "libc++abi.a"):
        shutil.copy2(cxx / "lib" / library, libraries / library)
    (libraries / "34/libc++.a").write_text("INPUT(-lc++_static -lc++abi)\n")
    (kit / "licenses").mkdir()
    shutil.copyfile(clang / "NOTICE", kit / "licenses/llvm.txt")
    shutil.copyfile(source / "bionic/libc/NOTICE", kit / "licenses/bionic.txt")


def build(work, out):
    try:
        source, output = (Path(os.environ[f"ANYOS_ANDROID_{part}"]).resolve() for part in ("SOURCE", "OUTPUT"))
    except KeyError:
        raise SystemExit("AXE needs the tools of the Android sources. Make them as scripts/android/README.md says, "
                         "or leave Android out with -DANYOS_AXE_RUNTIME=OFF.") from None
    assemble(source, output, out)


if __name__ == "__main__":
    target = Path(sys.argv[1]).resolve()
    target.mkdir(parents=True)
    build(None, target)
