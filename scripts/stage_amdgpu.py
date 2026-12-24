#!/usr/bin/env python3
"""Put AMD's open graphics driver and its firmware into a system root.

    scripts/stage_amdgpu.py --check           can this machine provide them?
    scripts/stage_amdgpu.py SYSROOT WORKDIR STAMP   build or reuse them, then copy
    scripts/stage_amdgpu.py --remove SYSROOT

The driver is built by build_drm_module.py. The firmware comes unchanged from
linux-firmware, and drivers/gpu/amd/linux/firmware.sha256 names each file.
Without a network the system root stays without the driver: a warning, status 0
and no STAMP, so the next build tries again. Any other failure is an error.
Finished builds live in ANYOS_CACHE (default ~/.cache/anyos), named after what
they were made from.
"""
import argparse
import fcntl
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MANIFEST = ROOT / "drivers/gpu/amd/linux/firmware.sha256"
SOURCES = ["scripts/build_drm_module.py", "drivers/linuxkpi", "drivers/gpu/linux", "drivers/gpu/amd/linux",
           "drivers/module/include"]
RELEASE = "refs/tags/20250917"
MIRRORS = ["https://gitlab.com/kernel-firmware/linux-firmware.git",
           "https://git.kernel.org/pub/scm/linux/kernel/git/firmware/linux-firmware.git"]
CACHE = Path(os.environ.get("ANYOS_CACHE") or
             Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "anyos") / "amdgpu"
# A dead connection ends after half a minute.
NETWORK = {"GIT_HTTP_LOW_SPEED_LIMIT": "1000", "GIT_HTTP_LOW_SPEED_TIME": "30", "GIT_TERMINAL_PROMPT": "0"}
MODULE = ("amdgpu.mod", "amdgpu.licences.txt")


class Offline(Exception):
    pass


def digest(data):
    return hashlib.sha256(data).hexdigest()


def module_id():
    every = hashlib.sha256()
    for source in SOURCES:
        path = ROOT / source
        for file in sorted(p for p in path.rglob("*") if p.is_file()) if path.is_dir() else [path]:
            if file != MANIFEST and "__pycache__" not in file.parts:
                every.update(f"{file.relative_to(ROOT)} {digest(file.read_bytes())}\n".encode())
    return every.hexdigest()[:32]


def firmware():
    return [line.split() for line in MANIFEST.read_text().splitlines()]


def intact(folder, files):
    return all((folder / name).is_file() and digest((folder / name).read_bytes()) == sha for sha, name in files)


def recorded(folder):
    """The files of a finished module, or nothing if it is not complete."""
    sums = folder / "SHA256SUMS"
    files = [line.split() for line in sums.read_text().splitlines()] if sums.is_file() else []
    return files if files and intact(folder, files) else []


def publish(target, fill):
    """Make the complete directory appear at once."""
    part = Path(tempfile.mkdtemp(prefix=target.name + ".", dir=target.parent))
    try:
        fill(part)
        shutil.rmtree(target, ignore_errors=True)
        part.rename(target)
    finally:
        shutil.rmtree(part, ignore_errors=True)


def build_module(work):
    def fill(part):
        built = subprocess.run([sys.executable, ROOT / "scripts/build_drm_module.py", "--driver", "amdgpu",
                                "--output", work])
        if built.returncode == 75:
            raise Offline("the sources of the driver could not be downloaded")
        built.check_returncode()
        for name in MODULE:
            shutil.copyfile(work / name, part / name)
        (part / "SHA256SUMS").write_text("".join(f"{digest((part / n).read_bytes())} {n}\n" for n in MODULE))
    return fill


def fetch_firmware(part):
    files = firmware()
    for mirror in MIRRORS:
        with tempfile.TemporaryDirectory(dir=part.parent) as work:
            git = ["git", "-C", work]
            try:
                subprocess.run(["git", "clone", "-q", "--depth", "1", "--filter=blob:none", "--no-checkout",
                                "--branch", RELEASE.rsplit("/", 1)[1], mirror, work], check=True,
                               stderr=subprocess.DEVNULL)
                subprocess.run([*git, "sparse-checkout", "set", "--no-cone", *("/" + name for _, name in files)],
                               check=True)
                subprocess.run([*git, "checkout", "-q"], check=True)
            except subprocess.CalledProcessError:
                print(f"No firmware from {mirror}", file=sys.stderr)
                continue
            if not intact(Path(work), files):
                sys.exit(f"The firmware from {mirror} does not match {MANIFEST.name}")
            for _, name in files:
                (part / name).parent.mkdir(exist_ok=True)
                shutil.copyfile(Path(work) / name, part / name)
            return
    raise Offline("the firmware could not be downloaded")


def remove(sysroot):
    for name in MODULE:
        (sysroot / "System/Drivers/modules" / name).unlink(missing_ok=True)
    shutil.rmtree(sysroot / "System/Drivers/firmware/amdgpu", ignore_errors=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--remove", action="store_true")
    parser.add_argument("sysroot", type=Path, nargs="?")
    parser.add_argument("work", type=Path, nargs="?")
    parser.add_argument("stamp", type=Path, nargs="?")
    args = parser.parse_args()
    if args.remove:
        return remove(args.sysroot)
    module = CACHE / module_id()
    blobs = CACHE / ("firmware-" + digest(MANIFEST.read_bytes())[:32])
    if args.check:
        missing = [t for t in ("clang", "git", "awk", "ld", "nm", "strip") if not shutil.which(t)]
        if missing and not recorded(module):
            sys.exit("missing " + ", ".join(missing))
        return
    os.environ.update(NETWORK)
    if args.stamp:
        args.stamp.unlink(missing_ok=True)
    remove(args.sysroot)
    CACHE.mkdir(parents=True, exist_ok=True)
    with (CACHE / "lock").open("w") as lock:  # other builds wait for the result
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            if not intact(blobs, firmware()):
                publish(blobs, fetch_firmware)
            if not recorded(module):
                publish(module, build_module(args.work.resolve()))
        except Offline as why:
            print(f"WARNING: The image will not contain AMD's graphics driver: {why}", file=sys.stderr)
            return
    modules = args.sysroot / "System/Drivers/modules"
    target = args.sysroot / "System/Drivers/firmware/amdgpu"
    modules.mkdir(parents=True, exist_ok=True)
    target.mkdir(parents=True)
    for name in MODULE:
        shutil.copyfile(module / name, modules / name)
    for _, name in firmware():
        shutil.copyfile(blobs / name, target / Path(name).name)
    if args.stamp:
        args.stamp.touch()


if __name__ == "__main__":
    main()
