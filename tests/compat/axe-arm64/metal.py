#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compile the MXE Metal backend against the ARM64 AXE cache and test AIR on Lavapipe."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import inspect
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

import window

HERE = window.HERE
ROOT = HERE.parents[2]
METAL = ROOT / "system/mxe/metal"
sys.path.insert(0, str(ROOT / "scripts"))
import build_axe_lavapipe as vk


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def build(output, cache, ndk, jobs):
    # Reuse the Android ABI of AXE's LLVM libraries. The host LLVM may be
    # a different version and use another implementation of the C++ library.
    key = vk.key(inspect.getsource(vk.llvm), vk.LLVM[2], vk.NDK[2], vk.ARM64.name)
    llvm = cache / ("llvm-" + key)
    driver = cache / vk.name(vk.ARM64) / "vulkan.lavapipe.so"
    archive = cache / vk.VENUS_MESA[0]
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != vk.VENUS_MESA[2]:
            raise RuntimeError(f"wrong Mesa archive: {archive}")
    # NDK r27 lacks the VK_KHR_dynamic_rendering_local_read declarations.
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        vk.unpack(archive, work / "mesa", "include/vulkan", "include/vk_video")
        cxx = ["clang++", "--target=aarch64-linux-android34", "--sysroot", ndk / "sysroot",
               "-I", work / "mesa/include", "-isystem", llvm / "include", "-I", METAL,
               "-std=c++20", "-fno-exceptions", "-fno-rtti", "-O2", "-DNDEBUG",
               "-ffunction-sections", "-fdata-sections", "-fPIC"]

        def compile_one(source):
            obj = work / (source.stem + ".o")
            run(*cxx, "-c", source, "-o", obj)
            return obj

        with ThreadPoolExecutor(jobs) as pool:
            objects = list(pool.map(compile_one, sorted(METAL.glob("*.cpp"))))
        run("llvm-ar", "rcs", work / "libmetal.a", *objects)
        libs = subprocess.check_output([llvm / "bin/llvm-config", "--link-static", "--libfiles",
                                        "passes", "bitreader"], text=True).split()
        runtime = ndk / "lib/clang/18/lib/linux"
        run(*cxx, "-fPIE", "-pie", "-fuse-ld=lld", "-nodefaultlibs",
            f"-Wl,--threads={jobs},--gc-sections", HERE / "metal.cpp", work / "libmetal.a", *libs,
            "-L", runtime / "aarch64", "-lc++_static", "-lc++abi", "-lunwind",
            runtime / "libclang_rt.builtins-aarch64-android.a", driver,
            "-llog", "-ldl", "-lm", "-lc", "-o", work / "mxe-metal")
        run("llvm-as", ROOT / "tests/mxe/metal/shaders.ll", "-o", work / "shaders.bc")
        for name in ("libmetal.a", "mxe-metal", "shaders.bc"):
            (work / name).replace(output / name)
    # The driver is loaded by its SONAME. No device file or host GPU required.
    shutil.copyfile(driver, output / "libvulkan_lvp.so")


def native(output, tree, jobs):
    runtime = tree / "apex/com.android.runtime"
    libraries = [output, runtime / "lib64/bionic", tree / "system/lib64"]
    env = dict(os.environ, LD_LIBRARY_PATH=os.pathsep.join(map(str, libraries)),
               LP_NUM_THREADS=str(jobs))
    run(runtime / "bin/linker64", output / "mxe-metal", output / "shaders.bc", env=env, timeout=90)


def probe(guest):
    window.image.sign_in(guest)
    guest.enter("lxe run /opt/axe/tree/system/bin/inside /opt/axe/tree /system/bin/mxe-metal /system/bin/shaders.bc")
    exited = rb"lxe exit: tid=\d+ parent=\d+ code=(\d+) waiter=[1-9]"
    result = guest.wait(exited, 180)
    checks = (b"PASS Metal AIR group sums", b"PASS Metal AIR triangle, 4096 pixels")
    if re.search(exited, result)[1] != b"0" or not all(tag in result for tag in checks):
        raise RuntimeError(f"guest Metal probe failed: {result[-700:]!r}")
    print("PASS guest Metal AIR group sums and all 4096 pixels", flush=True)


def guest_test(output, image, kernel, mkimage):
    with tempfile.TemporaryDirectory(prefix="axe-metal-") as tmp:
        work = Path(tmp)
        tree = work / "add/System/var/lxe/rootfs/opt/axe/tree/system"
        (tree / "bin").mkdir(parents=True)
        (tree / "lib64").mkdir()
        for name in ("mxe-metal", "shaders.bc"):
            shutil.copyfile(output / name, tree / "bin" / name)
        shutil.copyfile(output / "libvulkan_lvp.so", tree / "lib64/libvulkan_lvp.so")
        run("clang", "-static", "-O2", HERE / "inside.c", "-o", tree / "bin/inside")
        run("cp", "--sparse=always", image, work / "test.img")
        run(mkimage.resolve(), "--arm64", "--image-size", str(image.stat().st_size >> 20),
            "--sysroot", "add", "--output", "test.img", cwd=work, stdout=subprocess.DEVNULL)
        try:
            window.image.check(work, kernel, probe, cpu="max", memory="3G")
        finally:
            if (work / "serial").exists():
                shutil.copyfile(work / "serial", output / "guest.log")


if __name__ == "__main__":
    build_dir = Path("build/arm64")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ndk", type=Path, help="toolchains/llvm/prebuilt/linux-x86_64 of NDK r27c")
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--output", type=Path, default=build_dir / "metal")
    parser.add_argument("--tree", type=Path, help="also run on this ARM64 Linux computer with AXE's Android tree")
    parser.add_argument("--image", type=Path, help="also run on a temporary copy of this ARM64 AXE disk")
    parser.add_argument("--kernel", type=Path, default=build_dir / "kernel.elf")
    parser.add_argument("--mkimage", type=Path, default=build_dir / "tools/mkimage")
    parser.add_argument("--jobs", type=int, choices=range(1, 3), default=2)
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    build(out, args.cache.resolve(), args.ndk.resolve(), args.jobs)
    if args.tree:
        native(out, args.tree.resolve(), args.jobs)
    if args.image:
        guest_test(out, args.image, args.kernel, args.mkimage)
