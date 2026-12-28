#!/usr/bin/env python3
"""Build Mesa's Vulkan for the Android tree of AXE: lavapipe and Venus.

build_axe_lavapipe.py OUTPUT --ndk BIN
OUTPUT receives vulkan.lavapipe.so, vulkan.venus.so and the licenses. Lavapipe
draws on the processor. LLVM is linked in, because it compiles shaders to
machine code with it. Venus hands the work to the graphics interface of anyOS,
see docs/graphics-api.md. It shares its changes with LXE, only the way of a
picture to an Android window is its own.
"""
import argparse
import inspect
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
from typing import NamedTuple

from build_axe import acquire
from build_axe_tree import NDK, keep, key, run

RUNTIME = Path(__file__).resolve().parents[1] / "bin/axe/runtime"
MESA = ("mesa-25.0.7.tar.xz", "https://archive.mesa3d.org/mesa-25.0.7.tar.xz",
        "592272df3cf01e85e7db300c449df5061092574d099da275d19e97ef0510f8a6")
# The driver of the virtual graphics card is newer: it passes ray tracing on.
VENUS_MESA = ("mesa-25.1.9.tar.xz", "https://archive.mesa3d.org/mesa-25.1.9.tar.xz",
              "412df33a1bb3c785ed698555a3972118a37c458e7accf6ae53f4bb87b3db454a")
LLVM = ("llvm-project-19.1.7.src.tar.xz",
        "https://github.com/llvm/llvm-project/releases/download/llvmorg-19.1.7/llvm-project-19.1.7.src.tar.xz",
        "82401fea7b79d0078043f7598b835284d6650a75b93e64b6f761ea7b63097501")
DRM = ("libdrm-2.4.124.tar.xz", "https://dri.freedesktop.org/libdrm/libdrm-2.4.124.tar.xz",
       "ac36293f61ca4aafaf4b16a2a7afff312aa4f5c37c9fbd797de9e3c0863ca379")
SOURCES = (MESA, VENUS_MESA, LLVM, DRM)
PATCHES = (*(RUNTIME / f"lavapipe{name}.patch" for name in ("", "-raster", "-micromap", "-samplers", "-window", "-video")), RUNTIME / "pictures.patch",
           # Textures packed as BC7, shared with the graphics service.
           Path(__file__).resolve().parents[1] / "drivers/gpu/service/mesa.patch")
SHARED = Path(__file__).resolve().parent / "lxe-mesa"
VENUS = (SHARED / "venus.patch", SHARED / "wake.patch", SHARED / "lost.patch", SHARED / "commands.patch", SHARED / "rings.patch", RUNTIME / "venus/window.patch", RUNTIME / "venus/unpack.patch",
         RUNTIME / "pictures.patch", RUNTIME / "venus/pictures.patch")
VENUS_FILES = (SHARED / "vn_renderer_lxe.c", *(RUNTIME / "venus" / name for name in (
    "vn_android_axe.c", "vn_pictures.c", "vn_pictures.h", "vn_unpack.c", "vn_unpack.h", "unpack_etc2.comp")))
PYTHON = ("meson==1.6.1", "mako==1.3.10", "pyyaml==6.0.3", "packaging==25.0")
# Program and the Debian or Ubuntu package it comes from.
TOOLS = {"m4": "m4", "bison": "bison", "flex": "flex", "glslangValidator": "glslang-tools"}


class Processor(NamedTuple):
    """What the tools call the processor that Android runs on."""
    name: str
    backend: str  # of LLVM
    architecture: str  # for LLVM_TARGET_ARCH

    @property
    def triple(self):
        return f"{self.name}-unknown-linux-android34"


X86_64 = Processor("x86_64", "X86", "X86_64")
ARM64 = Processor("aarch64", "AArch64", "AArch64")


def unpack(archive, target, *folders):
    """The top folder of an archive becomes TARGET."""
    with tarfile.open(archive) as source:
        top = source.next().name.split("/")[0]
    with tarfile.open(archive) as source:
        wanted = [m for m in source if not folders or m.name.startswith(tuple(f"{top}/{f}/" for f in folders))]
        source.extractall(target.parent / "unpack", wanted, filter="data")
    (target.parent / "unpack" / top).rename(target)


def tools(work):
    """The environment with every host program that Mesa's build runs."""
    env = dict(os.environ)
    python = work / "python"
    run(sys.executable, "-m", "venv", python)
    run(python / "bin/pip", "-q", "--disable-pip-version-check", "install", *PYTHON)
    env["PATH"] = f"{python}/bin:{env['PATH']}"
    missing = [package for program, package in TOOLS.items() if not shutil.which(program)]
    if missing:
        # Unpacked for this build only; needs no rights.
        packages, root = work / "packages", work / "tools"
        packages.mkdir()
        try:
            run("apt-get", "download", "-qq", *missing, cwd=packages)
            for package in packages.glob("*.deb"):
                run("dpkg", "-x", package, root)
        except (OSError, subprocess.CalledProcessError) as error:
            raise RuntimeError(f"building AXE needs these packages: {' '.join(missing)}") from error
        env["PATH"] = f"{root}/usr/bin:{env['PATH']}"
        if "bison" in missing:
            env["BISON_PKGDATADIR"] = f"{root}/usr/share/bison"
        env["M4"] = shutil.which("m4", path=env["PATH"])
    return env


def llvm(cache, toolchain, jobs, work, out, cpu):
    source, build = work / "llvm", work / "llvm-build"
    unpack(acquire(cache, LLVM), source, "llvm", "cmake", "third-party")
    off = ("ENABLE_ZLIB", "ENABLE_ZSTD", "ENABLE_LIBXML2", "ENABLE_LIBEDIT", "ENABLE_RTTI", "ENABLE_ASSERTIONS",
           "INCLUDE_TESTS", "INCLUDE_EXAMPLES", "INCLUDE_BENCHMARKS", "INCLUDE_DOCS", "BUILD_TOOLS", "BUILD_UTILS")
    run("cmake", "-S", source / "llvm", "-B", build, "-G", "Ninja", "-DCMAKE_BUILD_TYPE=Release",
        f"-DCMAKE_TOOLCHAIN_FILE={toolchain}", f"-DCMAKE_INSTALL_PREFIX={out}", f"-DLLVM_TARGETS_TO_BUILD={cpu.backend}", f"-DLLVM_TARGET_ARCH={cpu.architecture}",
        f"-DLLVM_HOST_TRIPLE={cpu.triple}", f"-DLLVM_DEFAULT_TARGET_TRIPLE={cpu.triple}",
        # llvm-config has to run here, so it must not need Android's libraries.
        "-DCMAKE_EXE_LINKER_FLAGS=-static -static-libstdc++",
        "-DCROSS_TOOLCHAIN_FLAGS_NATIVE=-DCMAKE_C_COMPILER=cc;-DCMAKE_CXX_COMPILER=c++",
        *(f"-DLLVM_{name}=OFF" for name in off), stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, f"-j{jobs}", "llvm-config", "llvm-libraries", stdout=subprocess.DEVNULL)
    run("ninja", "-C", build, "install-llvm-libraries", "install-llvm-headers", stdout=subprocess.DEVNULL)
    (out / "bin").mkdir()
    shutil.copy2(build / "bin/llvm-config", out / "bin/llvm-config")  # finds the rest from where it lies
    shutil.copyfile(source / "llvm/LICENSE.TXT", out / "LICENSE.TXT")


def library(cache, ndk, toolchain, jobs, work, out, cpu=X86_64):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline AXE cache has no lavapipe build")
    env = tools(work)
    unpack(acquire(cache, MESA), work / "mesa")
    unpack(acquire(cache, DRM), work / "drm")
    unpack(acquire(cache, VENUS_MESA), work / "venus")
    for source, patches in (("mesa", PATCHES), ("venus", VENUS)):
        run("git", "apply", "--unidiff-zero", f"--directory={source}", *patches, cwd=work, env={**env, "GIT_CEILING_DIRECTORIES": str(work.parent)})
    for file in VENUS_FILES:
        shutil.copy2(file, work / "venus/src/virtio/vulkan")
    # Apart, so that a change to the patch does not build it again.
    name = "llvm-" + key(inspect.getsource(llvm), LLVM[2], NDK[2], cpu.name)
    compiler = keep(cache, name, lambda work, out: llvm(cache, toolchain, jobs, work, out, cpu), name)
    config = compiler / "bin/llvm-config"
    # Only what this build made, never a library of this computer.
    packages, finder = work / "pkgconfig", work / "pkg-config"
    packages.mkdir()
    finder.write_text(f"#!/bin/sh\nPKG_CONFIG_LIBDIR={shlex.quote(str(packages))} PKG_CONFIG_PATH= exec {shutil.which('pkg-config')} \"$@\"\n")
    finder.chmod(0o755)
    hidden = ":".join(["libc++_static.a", "libc++abi.a", *sorted(p.name for p in compiler.glob("lib/libLLVM*.a"))])
    flags = f"['-static-libstdc++', '-Wl,-Bsymbolic', '-Wl,--gc-sections', '-Wl,--exclude-libs,{hidden}']"
    cross = work / "cross.ini"
    cross.write_text(f"""[binaries]
c = '{ndk}/{cpu.name}-linux-android34-clang'
cpp = '{ndk}/{cpu.name}-linux-android34-clang++'
ar = '{ndk}/llvm-ar'
strip = '{ndk}/llvm-strip'
llvm-config = '{config}'
pkg-config = '{finder}'
[built-in options]
c_args = ['-Wno-everything']
cpp_args = ['-Wno-everything']
c_link_args = {flags}
cpp_link_args = {flags}
[host_machine]
system = 'android'
cpu_family = '{cpu.name}'
cpu = '{cpu.name}'
endian = 'little'
""")
    quiet = dict(env=env, stdout=subprocess.DEVNULL)
    prefix = work / "drm-out"
    run("meson", "setup", work / "drm-build", work / "drm", f"--cross-file={cross}", "--buildtype=release", "--default-library=static",
        f"--prefix={prefix}", "--libdir=lib", *(f"-D{name}=disabled" for name in (
            "intel", "radeon", "amdgpu", "nouveau", "vmwgfx", "freedreno", "etnaviv", "vc4", "man-pages", "cairo-tests", "valgrind")),
        "-Dtests=false", **quiet)
    run("ninja", "-C", work / "drm-build", "install", **quiet)
    shutil.copyfile(prefix / "lib/pkgconfig/libdrm.pc", packages / "libdrm.pc")
    common = (f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "-Dplatforms=android", "-Dplatform-sdk-version=34",
              "-Dandroid-stub=true", "-Dandroid-strict=false", "-Dopengl=false", "-Dbuild-tests=false", "-Dvideo-codecs=",
              *(f"-D{name}=disabled" for name in (
                  "android-libbacktrace", "egl", "gles1", "gles2", "gbm", "glx", "zstd", "xmlconfig", "expat")))
    for name, source, path, options in (
            ("lavapipe", "mesa", "src/gallium/targets/lavapipe/libvulkan_lvp.so",
             ("-Dgallium-drivers=llvmpipe", "-Dvulkan-drivers=swrast", "-Dllvm=enabled", "-Dshared-llvm=disabled", "-Dcpp_rtti=false",
              "-Dshared-glapi=disabled")),
            ("venus", "venus", "src/virtio/vulkan/libvulkan_virtio.so",
             # Venus reads structures through their common head, which the rules of C do not allow.
             ("-Dgallium-drivers=", "-Dvulkan-drivers=virtio", "-Dllvm=disabled", "-Dc_args=-Wno-everything -fno-strict-aliasing"))):
        build = work / f"{name}-build"
        run("meson", "setup", build, work / source, *common, *options, **quiet)
        run("ninja", "-C", build, f"-j{jobs}", path, **quiet)
        run(ndk / "llvm-strip", "-o", out / f"vulkan.{name}.so", build / path)
    licenses = out / "licenses"
    licenses.mkdir()
    shutil.copyfile(work / "mesa/docs/license.rst", licenses / "mesa.txt")
    shutil.copyfile(compiler / "LICENSE.TXT", licenses / "llvm.txt")
    # The shader for ASTC has other authors than the rest of Mesa.
    shader = (work / "venus/src/compiler/glsl/astc_decoder.glsl").read_text()
    (licenses / "astc-decoder.txt").write_text(next(c for c in re.findall(r"/\*.*?\*/", shader, re.S) if "Permission is" in c) + "\n")
    text = (work / "drm/xf86drm.h").read_text()
    (licenses / "libdrm.txt").write_text(next(c for c in re.findall(r"/\*.*?\*/", text, re.S) if "Permission is" in c) + "\n")


def name(cpu=X86_64):
    """Of the cache entry: everything that decides about its content."""
    return "lavapipe-" + key(Path(__file__), *PATCHES, *VENUS, *VENUS_FILES, NDK[2], cpu.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--ndk", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True, help="an empty folder")
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    from build_axe_tree import cmake_toolchain
    for folder in (args.output, args.work):
        folder.mkdir(parents=True, exist_ok=True)
    work, ndk = args.work.resolve(), args.ndk.resolve()
    library(args.cache.resolve(), ndk, cmake_toolchain(ndk, work), args.jobs, work, args.output.resolve())


if __name__ == "__main__":
    main()
