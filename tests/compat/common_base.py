#!/usr/bin/env python3
"""Publish a clean anyOS UEFI build once and fork inexpensive VM overlays."""
import argparse
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2] / "build/common-base"
DISK = "anyos-uefi.img"
SIZE_MIB = 16384  # Sparse space for large offline installers and their output.
KERNEL = "kernel/x86_64-anyos/release/anyos_kernel.elf"


def refresh(root, args):
    """Only the coordinator fetches and builds. Never relabel an existing build."""
    repo = Path(__file__).resolve().parents[2]
    root.mkdir(parents=True, exist_ok=True)
    with (root / ".refresh.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        subprocess.run(["git", "fetch", "origin", "main"], cwd=repo, check=True)
        commit = subprocess.check_output(["git", "rev-parse", "origin/main"], cwd=repo, text=True).strip()
        if args.integrated:
            head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
            if subprocess.run(["git", "merge-base", "--is-ancestor", commit, head], cwd=repo).returncode:
                raise SystemExit("Integrate origin/main before publishing the local test build")
            commit = head
        current = (root / "current").resolve()
        flavor = "clean" if args.clean else "lxe"
        if current.exists():
            meta = json.loads((current / "manifest.json").read_text())
            if (meta["commit"] == commit and meta["flavor"] == flavor and
                    meta["size"] == SIZE_MIB << 20 and
                    (current / DISK).is_file() and not args.force):
                with (current / DISK).open("rb") as stream:
                    if (not os.fstat(stream.fileno()).st_mode & 0o222 and
                            hashlib.file_digest(stream, "sha256").hexdigest() == meta["sha256"]):
                        print("Reusing", current)
                        return
        with tempfile.TemporaryDirectory(dir=root) as work:
            folder = Path(work)
            source, build = folder / "source", folder / "build"
            (folder / "corefs").symlink_to((repo.parent / "corefs").resolve(strict=True))
            subprocess.run(["git", "worktree", "add", "--detach", source, commit], cwd=repo, check=True)
            try:
                subprocess.run(["cmake", "-S", source, "-B", build, "-G", "Ninja",
                                "-DANYOS_BOOT_MODE=uefi", f"-DANYOS_IMAGE_SIZE_MIB={SIZE_MIB}",
                                *["-D" + option for option in args.define]], check=True)
                subprocess.run(["ninja", "-C", build, "-j", str(args.jobs), "uefi-image"], check=True)
                # Ninja has finished. Only its sysroot, boot files and host tools
                # are needed while both new and old images coexist.
                for name in ("user-target", "drv-target", "shlib-target", "dll-target"):
                    cache = build / name
                    if cache.is_dir() and not cache.is_symlink():
                        shutil.rmtree(cache)
                staged = None
                if not args.clean:
                    staged = folder / "staged"
                    tool = source / "scripts/lxe-base.py"
                    for command, extra in [("fetch", []), ("stage", ["--sysroot", build / "sysroot",
                                                                    "--output", staged])]:
                        subprocess.run([sys.executable, tool, command, "--cache", root / "packages",
                                        *extra], check=True)
                publish(root, source, build, None, current=args.clean)
                if staged:
                    publish(root, source, build, staged)
            finally:
                subprocess.run(["git", "worktree", "remove", "--force", source], cwd=repo, check=True)


def share_models(previous, incoming):
    """Reuse identical read-only models without linking any guest disks."""
    relative = Path("sysroot/System/Library/Models")
    source, target = previous / relative, incoming / relative
    if source.resolve() != source or target.resolve() != target:
        return
    for new in target.glob("*.gguf"):
        old = source / new.name
        if new.is_symlink() or old.is_symlink() or not new.is_file() or not old.is_file():
            continue
        a, b = old.stat(), new.stat()
        if (a.st_mode & 0o222 or a.st_size != b.st_size or a.st_dev != b.st_dev or
                a.st_uid != b.st_uid or a.st_gid != b.st_gid or
                a.st_mode != b.st_mode & ~0o222 or new.samefile(old)):
            continue
        with old.open("rb") as left, new.open("rb") as right:
            if hashlib.file_digest(left, "sha256").digest() != hashlib.file_digest(right, "sha256").digest():
                continue
        # The staging directory is private. Atomic replacement leaves the
        # independent copy intact on filesystems without hard link support.
        with tempfile.TemporaryDirectory(dir=incoming) as temp:
            link = Path(temp) / "model"
            try:
                os.link(old, link)
                link.replace(new)
            except OSError:
                continue


def publish(root, source, build, staged, current=True):
    commit = subprocess.check_output(["git", "-C", source, "rev-parse", "HEAD"], text=True).strip()
    versions = root / "versions"
    versions.mkdir(parents=True, exist_ok=True)
    flavor = "lxe" if staged else "clean"
    with tempfile.TemporaryDirectory(dir=versions) as work:
        tmp = Path(work)
        for name in ("bootx64.efi", KERNEL, "buildsystem/mkimage", "buildsystem/anyelf"):
            (tmp / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(build / name, tmp / name)
        # The private build and staging trees live on this filesystem and
        # are discarded after publication. Move them without a second copy.
        (staged or build / "sysroot").rename(tmp / "sysroot")
        share_models((root / "clean").resolve(), tmp)
        disk = tmp / DISK
        if staged:
            if not (tmp / "sysroot/System/var/lxe/rootfs/usr/bin/apt").is_file():
                raise ValueError("missing staged LXE apt")
            subprocess.run([tmp / "buildsystem/mkimage", "--uefi", "--reset", "--bootloader",
                            tmp / "bootx64.efi", "--kernel", tmp / KERNEL, "--output", disk,
                            "--image-size", str(SIZE_MIB), "--sysroot", tmp / "sysroot"], check=True)
        else:
            (build / DISK).rename(disk)
        with disk.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        manifest = dict(commit=commit, flavor=flavor, sha256=digest, size=disk.stat().st_size,
                        published=datetime.datetime.now(datetime.timezone.utc).isoformat())
        if staged:
            lock = tmp / "sysroot/System/share/lxe/base.lock.json"
            manifest["lxe_sha256"] = hashlib.sha256(lock.read_bytes()).hexdigest()
        (tmp / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        dest = versions / f"{commit[:12]}-{flavor}-{digest[:16]}"
        if dest.exists():
            with (dest / DISK).open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                    raise ValueError("published version damaged, quarantine it before retrying")
        else:
            subprocess.run(["chmod", "-R", "a-w", tmp], check=True)
            tmp.rename(dest)
    for name in ([flavor, "current"] if current else [flavor]):
        link = root / f".{name}-{os.getpid()}"
        link.symlink_to(dest.relative_to(root))
        link.replace(root / name)
    print(dest)


def check_baseline(disk, disk_format, root=ROOT):
    """Reject superseded shared images, including indirect qcow2 backing files."""
    base = disk
    if disk_format == "qcow2":
        chain = json.loads(subprocess.check_output(
            ["qemu-img", "info", "--output=json", "--backing-chain", "-f", "qcow2", disk]))
        base = Path(chain[-1]["filename"]).resolve(strict=True)
    if base.name != DISK or base.parent.parent != (root / "versions").resolve():
        return  # Standalone installer and custom disk tests.
    meta = json.loads((base.parent / "manifest.json").read_text())
    variant = "clean" if meta["flavor"] == "clean" else "current"
    expected = (root / variant).resolve(strict=True)
    if base.parent != expected:
        raise ValueError(f"Stale VM base {base.parent.name}, recreate overlay on {expected.name}")
    print(f"VM baseline {meta['commit']} ({meta['flavor']})", flush=True)


def overlay(base, output, files):
    if output.exists() or output.is_symlink():
        raise FileExistsError(output)
    base = base.resolve(strict=True)
    disk = base / DISK
    meta = json.loads((base / "manifest.json").read_text())
    if disk.stat().st_mode & 0o222 or disk.stat().st_size != meta["size"]:
        raise ValueError("expected a read-only published image")
    with tempfile.TemporaryDirectory(dir=output.parent) as work:
        tmp = Path(work) / "vm.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, tmp], check=True)
        if files:
            from overlay_files import inject
            inject(disk, tmp, files)
        os.link(tmp, output)
    print(f'{output} backed by {base.name}')


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    commands = parser.add_subparsers(dest="command", required=True)
    pub = commands.add_parser("refresh")
    pub.add_argument("--integrated", action="store_true",
                     help="build committed HEAD after verifying it includes origin/main")
    pub.add_argument("--clean", action="store_true", help="publish only the minimal system")
    pub.add_argument("--force", action="store_true", help="rebuild even at the same commit")
    pub.add_argument("--jobs", type=int, default=6)
    pub.add_argument("-D", dest="define", action="append", default=[], help="CMake definition")
    vm = commands.add_parser("overlay")
    vm.add_argument("output", type=Path)
    vm.add_argument("--base", default="current", choices=["clean", "lxe", "current"])
    vm.add_argument("--put", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    args = parser.parse_args()
    root = args.root.resolve()
    if args.command == "refresh":
        refresh(root, args)
    else:
        from retention import record
        base = (root / args.base).resolve(strict=True)
        overlay(base, args.output, [(Path(src), dst) for src, dst in args.put])
        record(args.output, base / DISK)
