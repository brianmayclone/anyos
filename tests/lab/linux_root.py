#!/usr/bin/env python3
"""A small Linux directory with Mesa's drivers for tests on real cards.

    python3 tests/lab/linux_root.py DIRECTORY

The build host needs GCC and the Linux DRM headers drm/drm.h and drm/i915_drm.h.
Takes programs and libraries unchanged from Debian 12, with the checksums of
Debian's list, and adds tests/drivers/gles_client.c as /usr/bin/gles. Nothing
of it is part of anyOS or of its images for users.
"""
import argparse
import hashlib
import lzma
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
MIRROR = "https://deb.debian.org/debian"
CACHE = Path(os.environ.get("ANYOS_CACHE", Path.home() / ".cache/anyos")) / "debian-12"
WANTED = ["libegl1", "libgles2", "libegl-mesa0", "libgl1-mesa-dri", "libglx-mesa0", "mesa-vulkan-drivers", "vulkan-tools"]
# Not needed without a desktop, some of them are large.
LEFT_OUT = {"libc-bin", "debconf", "dpkg", "libgcc-s1-dev", "perl-base", "tar", "x11-common"}


def get(url):
    with urllib.request.urlopen(url, timeout=60) as answer:
        return answer.read()


def package_list():
    text = lzma.decompress(get(f"{MIRROR}/dists/bookworm/main/binary-amd64/Packages.xz")).decode()
    packages, offers = {}, {}
    for block in text.split("\n\n"):
        entry = dict(re.findall(r"^([A-Za-z0-9-]+): (.*)$", block, re.M))
        if "Package" not in entry:
            continue
        packages.setdefault(entry["Package"], entry)
        for name in re.findall(r"([a-z0-9][a-z0-9+.-]+)(?: \([^)]*\))?(?:,|$)", entry.get("Provides", "")):
            offers.setdefault(name, entry["Package"])
    return packages, offers


def closure(packages, offers):
    found, todo = {}, list(WANTED)
    while todo:
        name = todo.pop()
        name = name if name in packages else offers.get(name)
        if name is None or name in found or name in LEFT_OUT:
            continue
        found[name] = packages[name]
        for part in (packages[name].get("Depends", "") + "," + packages[name].get("Pre-Depends", "")).split(","):
            choice = re.match(r"\s*([a-z0-9][a-z0-9+.-]*)", part)
            if choice:
                todo.append(choice[1])
    return found


def fetch(entry):
    CACHE.mkdir(parents=True, exist_ok=True)
    file = CACHE / Path(entry["Filename"]).name
    if not file.exists() or hashlib.sha256(file.read_bytes()).hexdigest() != entry["SHA256"]:
        data = get(f"{MIRROR}/{entry['Filename']}")
        if hashlib.sha256(data).hexdigest() != entry["SHA256"]:
            raise SystemExit(f"{file.name} does not match Debian's checksum")
        file.write_bytes(data)
    return file


def make(target):
    packages, offers = package_list()
    chosen = closure(packages, offers)
    shutil.rmtree(target, ignore_errors=True)
    # Debian 12 has /bin and /lib as links into /usr.
    for name in ("bin", "sbin", "lib", "lib64"):
        (target / "usr" / name).mkdir(parents=True)
        (target / name).symlink_to(f"usr/{name}")
    for name in ("tmp", "dev", "proc", "sys", "etc"):
        (target / name).mkdir(exist_ok=True)
    for entry in chosen.values():
        with tempfile.TemporaryDirectory(prefix="anyos-deb-") as work:
            subprocess.run(["dpkg-deb", "-x", fetch(entry), work], check=True)
            for part in Path(work).iterdir():
                into = target / part.name if part.name not in ("bin", "sbin", "lib", "lib64") else target / "usr" / part.name
                shutil.copytree(part, into, symlinks=True, dirs_exist_ok=True)
    for waste in ("usr/share/doc", "usr/share/man", "usr/share/locale", "usr/share/X11", "usr/share/zoneinfo", "usr/lib/udev"):
        shutil.rmtree(target / waste, ignore_errors=True)
    libraries = target / "usr/lib/x86_64-linux-gnu"
    # GCC 15 defaults to GNU23. Its strtoul symbol requires glibc 2.38, but the lab uses 2.36.
    subprocess.run(["gcc", "-std=gnu11", "-O1", "-Wall", ROOT / "tests/drivers/gles_client.c", "-o", target / "usr/bin/gles",
                    f"-L{libraries}", "-l:libEGL.so.1", "-l:libGLESv2.so.2",
                    f"-Wl,-rpath-link,{libraries}", "-Wl,--allow-shlib-undefined"], check=True)
    return chosen


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    chosen = make(args.directory)
    size = sum(p.stat().st_size for p in args.directory.rglob("*") if p.is_file() and not p.is_symlink()) >> 20
    print(f"{len(chosen)} packages, {size} MiB: {', '.join(sorted(chosen))}")
