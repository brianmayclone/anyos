#!/usr/bin/env python3
"""Stage the installer and update metadata only on the media, leaving the shared sysroot intact."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from pack_update import package


def link_or_copy(src, dst):
    try:
        os.link(src, dst)
    except OSError:
        shutil.copyfile(src, dst)


def live_tree(root, accounts, target):
    """Everything of the live system, with links to the content in `root`."""
    top = {"Users", "install", "lxe.tar"}

    def skip(directory, names):
        rel = Path(directory).relative_to(root)
        if rel == Path("."):
            return [n for n in names if n in top]
        return ["users"] if rel == Path("System") else []

    shutil.copytree(root, target, symlinks=True, copy_function=link_or_copy, ignore=skip)
    shutil.copytree(accounts, target, symlinks=True, dirs_exist_ok=True)
    for folder in ("Shared/www", "settings", "live/.config"):
        (target / "Users" / folder).mkdir(parents=True, exist_ok=True)
    shutil.copytree(root / "install/Installer.app", target / "Applications/Installer.app",
                    copy_function=link_or_copy)
    # Programs know the live system by this file.
    with (target / "System/live").open("xb"):
        pass


def build(mkimage, version, installer, *options):
    args = list(options)
    accounts = None
    if "--live-accounts" in args:
        at = args.index("--live-accounts")
        accounts = Path(args[at + 1])
        del args[at:at + 2]
    source = Path(args[args.index("--sysroot") + 1])
    kernel = args[args.index("--kernel") + 1]
    loader = Path(args[args.index("--bootloader") + 1])
    with tempfile.TemporaryDirectory(dir=source.parent, prefix="installer-") as work:
        root = Path(work) / "tree"

        def skip(directory, names):
            rel = Path(directory).relative_to(source)
            if rel in (Path("Users"), Path("System/users"), Path("Libraries/sources")):
                return names
            if rel == Path("System/var/lxe/rootfs/opt"):
                # ISO 9660 has neither links nor lower case. The LXE archive has AXE.
                return names
            return [n for n in names if n.startswith(".")]

        shutil.copytree(source, root, symlinks=True, copy_function=link_or_copy, ignore=skip)
        # Exclusive creation prevents writes through existing links to the build tree.
        for folder in ("System", "System/Boot", "install"):
            path = root / folder
            if path.is_symlink():
                raise ValueError(f"Unexpected link at {folder}")
            path.mkdir(exist_ok=True)
        with (root / "System/version").open("xb") as f:
            f.write((version + "\n").encode("ascii"))
        with (root / "System/Boot/bootx64.efi").open("xb") as f:
            f.write(loader.read_bytes())
        shutil.copytree(installer, root / "install/Installer.app", copy_function=link_or_copy)
        manifest = root / "install/update.manifest"
        if manifest.exists() or manifest.is_symlink():
            raise ValueError("Reserved installer manifest path")
        flat = Path(work) / "krnl64"
        subprocess.run([mkimage, "--iso-kernel", kernel, flat], check=True)
        package(root, flat, manifest.parent, version, manifest_only=True)
        args[args.index("--sysroot") + 1] = str(root)
        if accounts:
            live = Path(work) / "live"
            live_tree(root, accounts, live)
            args += ["--iso-live", str(live)]
        subprocess.run([mkimage, *args], check=True)


if __name__ == "__main__":
    build(*sys.argv[1:])
