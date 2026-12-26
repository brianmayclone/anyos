#!/usr/bin/env python3
"""Build the Vulkan library of Linux programs, see docs/lxe/vulkan.md.

build_lxe_vulkan.py OUTPUT
OUTPUT receives libvulkan_anyos.so, its description for the Vulkan loader and
the licenses. It is Venus from Mesa, linked against Debian 12, the oldest system
that LXE offers.
"""
import argparse
import fcntl
import json
import os
from pathlib import Path
import shutil
import subprocess

from build_axe import acquire
from build_axe_lavapipe import VENUS_MESA, tools, unpack
from build_axe_tree import keep, key, link, run
from build_mxe_mesa import CLANG

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ROOT / "scripts/lxe-mesa"
PATCHES = ("venus", "wake", "lost", "commands", "device", "picture")
LIBRARY = "libvulkan_anyos.so"
# Where LXE puts it, see libs/liblxecore/src/rootfs/graphics.rs.
PLACE = f"/usr/local/lib/anyos/{LIBRARY}"
# Not among the libraries that Debian's own Vulkan drivers bring.
STATIC = ("libxcb-keysyms",)


def debian(cache, root):
    """The files of Debian to build against. These addresses stay when Debian updates a package."""
    root.mkdir()
    for name, (sha1, sha256) in json.loads((SOURCES / "packages.json").read_text()).items():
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
    libraries = root / "usr/lib/x86_64-linux-gnu"
    for name in STATIC:
        (libraries / f"{name}.so").unlink()
    return libraries


def mesa(env, *cmd):
    """Ninja and Meson report errors where they report progress."""
    done = subprocess.run([str(c) for c in cmd], env=env, stdout=subprocess.PIPE, text=True)
    if done.returncode:
        raise RuntimeError(f"{cmd[0]} failed:\n{done.stdout[-6000:]}")


def library(cache, jobs, work, out):
    if os.getenv("ANYOS_AXE_OFFLINE") == "1":
        raise RuntimeError("offline cache has no Vulkan library for LXE")
    env = tools(work)
    unpack(acquire(cache, VENUS_MESA), work / "mesa")
    for patch in PATCHES:
        run("patch", "-s", "--fuzz=0", "-p1", "-d", work / "mesa", "-i", SOURCES / f"{patch}.patch")
    shutil.copy(SOURCES / "vn_renderer_lxe.c", work / "mesa/src/virtio/vulkan")
    root = work / "debian"
    libraries = debian(cache, root)
    # Paths of the builder do not belong into the image.
    flags = [f"--sysroot={root}", "--target=x86_64-linux-gnu"]
    quoted = lambda values: "[" + ", ".join(f"'{v}'" for v in values) + "]"
    # Venus reads structures through their common head, which the rules of C do not allow.
    cross = work / "cross.ini"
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
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
""")
    build = work / "build"
    mesa(env, "meson", "setup", build, work / "mesa", f"--cross-file={cross}", "--buildtype=release", "-Db_ndebug=true", "--wrap-mode=nofallback",
        "-Dplatforms=x11", "-Dgallium-drivers=", "-Dvulkan-drivers=virtio", "-Dbuild-tests=false", "-Dvideo-codecs=",
        *(f"-D{part}=disabled" for part in ("llvm", "glx", "egl", "gbm", "gles1", "gles2", "libunwind", "valgrind",
                                            "lmsensors")))
    mesa(env, "ninja", "-C", build, f"-j{jobs}", "src/virtio/vulkan/libvulkan_virtio.so")
    run("strip", "-o", out / LIBRARY, build / "src/virtio/vulkan/libvulkan_virtio.so")
    needed = subprocess.run(["readelf", "-d", out / LIBRARY], check=True, capture_output=True, text=True).stdout
    if any(part in needed for part in STATIC):
        raise RuntimeError("the library needs a package that Debian's Vulkan drivers do not bring")
    (out / "anyos.x86_64.json").write_text(json.dumps(
        # LXE copies the library again when this file differs. Loaders ignore the last field.
        # Programs of 32 bits read it too, and pass it over because of library_arch.
        {"file_format_version": "1.0.1", "ICD": {"library_path": PLACE, "library_arch": "64", "api_version": "1.3.0"}, "build": name()}, indent=2) + "\n")
    licenses = out / "licenses"
    licenses.mkdir()
    shutil.copyfile(work / "mesa/docs/license.rst", licenses / "mesa.txt")
    for part in STATIC:
        shutil.copyfile(root / f"usr/share/doc/{part}1-dev/copyright", licenses / f"{part}.txt")


def name():
    """Of the cache entry: everything that decides about its content."""
    version = subprocess.run([CLANG, "--version"], check=True, capture_output=True, text=True).stdout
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
        kept = keep(cache, name(), lambda work, out: library(cache, args.jobs, work, out))
    shutil.rmtree(args.output, ignore_errors=True)
    link(kept, args.output)


if __name__ == "__main__":
    main()
