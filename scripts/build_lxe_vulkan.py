#!/usr/bin/env python3
"""Build the Vulkan library of Linux programs, see docs/lxe/vulkan.md.

build_lxe_vulkan.py OUTPUT
OUTPUT receives libvulkan_anyos.so, its description for the Vulkan loader and
the licenses, and in the folder i386 the same for programs of 32 bits. It is
Venus from Mesa, linked against Debian 12, the oldest system that LXE offers.
"""
import argparse
import fcntl
import json
import os
from pathlib import Path
import shutil
import subprocess
import typing

from build_axe import acquire
from build_axe_lavapipe import VENUS_MESA, tools, unpack
from build_axe_tree import keep, key, link, run
from build_mxe_mesa import CLANG

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "scripts/lxe-mesa"
PATCHES = ("venus", "wake", "lost", "commands", "rings", "device", "picture")
LIBRARY = "libvulkan_anyos.so"
# Where LXE puts them, see libs/liblxecore/src/rootfs/graphics.rs.
PLACE = "/usr/local/lib/anyos/"


class Width(typing.NamedTuple):
    bits: str
    cpu: str      # in the name of the description
    folder: str   # in OUTPUT and behind PLACE
    debian: str   # folder of the libraries
    packages: str
    family: str
    flags: tuple


WIDTHS = (
    Width("64", "x86_64", "", "x86_64-linux-gnu", "packages.json", "x86_64", ()),
    # Old programs call with a stack that is aligned to 4 bytes only.
    Width("32", "i686", "i386/", "i386-linux-gnu", "packages-i386.json", "x86", ("-msse2", "-mfpmath=sse", "-mstackrealign")),
)
# Not among the libraries that Debian's own Vulkan drivers bring.
STATIC = ("libxcb-keysyms",)


def debian(cache, root, width):
    """The files of Debian to build against. These addresses stay when Debian updates a package."""
    root.mkdir()
    for name, (sha1, sha256) in json.loads((SOURCES / width.packages).read_text()).items():
        run("dpkg-deb", "-x", acquire(cache, (f"debian-{name}-{sha256[:12]}.deb", f"https://snapshot.debian.org/file/{sha1}", sha256)), root)
    for name in ("lib", "lib64"):
        if not (root / name).exists():
            (root / name).symlink_to(f"usr/{name}")
        elif not (root / name).is_symlink():
            # Debian 12 joins these folders when it is installed.
            shutil.copytree(root / name, root / "usr" / name, symlinks=True, dirs_exist_ok=True)
            shutil.rmtree(root / name)
            (root / name).symlink_to(f"usr/{name}")
    # Absolute links would lead to the files of this computer.
    for path in root.rglob("*"):
        if path.is_symlink() and path.readlink().is_absolute():
            target = root / str(path.readlink()).lstrip("/")
            path.unlink()
            path.symlink_to(os.path.relpath(target, path.parent.resolve()))
    libraries = root / "usr/lib" / width.debian
    for name in STATIC:
        (libraries / f"{name}.so").unlink()
    return libraries


def mesa(env, *cmd):
    """Ninja and Meson report errors where they report progress."""
    done = subprocess.run([str(c) for c in cmd], env=env, stdout=subprocess.PIPE, text=True)
    if done.returncode:
        raise RuntimeError(f"{cmd[0]} failed:\n{done.stdout[-6000:]}")


def driver(cache, work):
    """The sources of the driver with the changes of anyOS in work/mesa. Returns the environment to build in."""
    env = tools(work)
    unpack(acquire(cache, VENUS_MESA), work / "mesa")
    for patch in PATCHES:
        run("patch", "-s", "--fuzz=0", "-p1", "-d", work / "mesa", "-i", SOURCES / f"{patch}.patch")
    shutil.copy(SOURCES / "vn_renderer_lxe.c", work / "mesa/src/virtio/vulkan")
    return env


def library(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no Vulkan library for LXE")
    env = driver(cache, work)
    for width in WIDTHS:
        place = out / width.folder
        place.mkdir(exist_ok=True)
        compile_for(width, cache, jobs, env, work, place)
    licenses = out / "licenses"
    licenses.mkdir()
    shutil.copyfile(work / "mesa/docs/license.rst", licenses / "mesa.txt")
    for part in STATIC:
        shutil.copyfile(work / f"debian{WIDTHS[0].bits}/usr/share/doc/{part}1-dev/copyright", licenses / f"{part}.txt")


def compile_for(width, cache, jobs, env, work, out):
    root = work / f"debian{width.bits}"
    libraries = debian(cache, root, width)
    # Paths of the builder do not belong into the image.
    flags = [f"--sysroot={root}", f"--target={width.cpu}-linux-gnu", *width.flags]
    quoted = lambda values: "[" + ", ".join(f"'{v}'" for v in values) + "]"
    # Venus reads structures through their common head, which the rules of C do not allow.
    cross = work / f"cross{width.bits}.ini"
    cross.write_text(f"""[binaries]
c = {quoted([CLANG, *flags])}
cpp = {quoted([f'{CLANG}++', *flags])}
ar = 'ar'
strip = 'strip'
pkg-config = 'pkg-config'
[built-in options]
c_args = {quoted([f'-ffile-prefix-map={work}=/src', '-Wno-everything', '-fno-strict-aliasing'])}
cpp_args = {quoted([f'-ffile-prefix-map={work}=/src', '-Wno-everything'])}
[properties]
sys_root = '{root}'
pkg_config_libdir = '{libraries}/pkgconfig:{root}/usr/share/pkgconfig'
[host_machine]
system = 'linux'
cpu_family = '{width.family}'
cpu = '{width.cpu}'
endian = 'little'
""")
    build = work / f"build{width.bits}"
    mesa(env, "meson", "setup", build, work / "mesa", f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "--wrap-mode=nofallback",
        "-Dplatforms=x11", "-Dgallium-drivers=", "-Dvulkan-drivers=virtio", "-Dbuild-tests=false", "-Dvideo-codecs=",
        *(f"-D{part}=disabled" for part in ("llvm", "glx", "egl", "gbm", "gles1", "gles2", "libunwind", "valgrind",
                                            "lmsensors")))
    mesa(env, "ninja", "-C", build, f"-j{jobs}", "src/virtio/vulkan/libvulkan_virtio.so")
    run("strip", "-o", out / LIBRARY, build / "src/virtio/vulkan/libvulkan_virtio.so")
    needed = subprocess.run(["readelf", "-d", out / LIBRARY], check=True, capture_output=True, text=True).stdout
    if any(part in needed for part in (*STATIC, "libudev")):
        raise RuntimeError("the library needs a package that Debian's Vulkan drivers do not bring")
    (out / f"anyos.{width.cpu}.json").write_text(json.dumps(
        # LXE copies the library again when this file differs. Loaders ignore the last field.
        # Every program reads both files, and passes over the wrong one because of library_arch.
        {"file_format_version": "1.0.1", "ICD": {"library_path": PLACE + width.folder + LIBRARY, "library_arch": width.bits, "api_version": "1.3.0"}, "build": name()}, indent=2) + "\n")


def name(shared=False):
    """Of the cache entry: everything that decides about its content. Finished parts for everyone come from one compiler."""
    version = "" if shared else subprocess.run([CLANG, "--version"], check=True, capture_output=True, text=True).stdout
    return "lxe-vulkan-" + key(Path(__file__), version, VENUS_MESA[2], *sorted(p for p in SOURCES.iterdir() if p.suffix != ".md"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cache", type=Path, default=os.getenv("ANYOS_AXE_CACHE", Path.home() / ".cache/anyos/axe"))
    parser.add_argument("--jobs", type=int, default=6)
    args = parser.parse_args()
    os.umask(0o022)
    args.cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    cache = args.cache.resolve()
    with (cache / "lxe-vulkan.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        kept = keep(cache, name(), lambda work, out: library(cache, args.jobs, work, out), name(True))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
