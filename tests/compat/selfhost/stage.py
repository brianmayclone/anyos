#!/usr/bin/env python3
"""Stage sources and the selected Rust toolchain for an isolated LXE build."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tarfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]


def stage(root, corefs, toolchain):
    base = root / "System/var/lxe/rootfs/opt/selfhost"
    base.mkdir(parents=True, exist_ok=False)
    shutil.copyfile(HERE / "build.sh", base / "build.sh")
    rust = Path(subprocess.check_output(
        ["rustup", "run", toolchain, "rustc", "--print", "sysroot"], text=True).strip())
    if not (rust / "lib/rustlib/src/rust/library").is_dir():
        raise RuntimeError(f"install rust-src for {toolchain}")
    for directory in ("lib", "bin"):
        shutil.copytree(rust / directory, base / "rust" / directory)
    stage_sources(base, corefs)


def stage_sources(base, corefs):
    # Keep dotfiles (including .cargo/config.toml) in the tar. The image
    # builder intentionally omits dotfiles when copying a sysroot.
    with tarfile.open(base / "source.tar", "w") as archive:
        for repo, name in [(REPO, "anyos"), (corefs, "corefs")]:
            paths = subprocess.check_output(["git", "ls-files", "-z"], cwd=repo)
            files = {Path(os.fsdecode(f)) for f in paths.split(b"\0") if f}
            if name == "anyos":
                # Include new source files in a development checkout, never
                # arbitrary untracked files such as local settings or keys.
                for folder in ("libs", "kernel", "bin", "system", "apps", "drivers"):
                    extra = subprocess.check_output(
                        ["git", "ls-files", "-oz", "--exclude-standard", "--", folder], cwd=repo)
                    for raw in extra.split(b"\0"):
                        item = Path(os.fsdecode(raw))
                        if item.suffix in (".rs", ".asm") or item.name in ("Cargo.toml", "LICENSE-MIT"):
                            files.add(item)
                # Extra build inputs outside the Rust source glob. Include
                # only the demo model, never other local inference weights.
                files.update(Path(asset) for asset in (
                    "apps/assistant/Info.conf",
                    "libs/libhttps/https.c",
                    "libs/libwifi/eap_tls.c",
                    "libs/libwifi/LICENSE.wpa_core",
                    "libs/libwifi/PATENTS.wpa_core",
                    "libs/libwifi/src/station-vectors.txt",
                    "libs/libwxecore/gdi.c",
                    "libs/libwxecore/profile.c",
                    "drivers/gpu/amd/gemv.cl",
                    "drivers/gpu/amd/gemv.gfx1036",
                    "drivers/gpu/amd/gemv.gfx1100",
                    "drivers/gpu/nvidia/gemv.ptx",
                    "drivers/gpu/nvidia/gemv.sm120",
                    "sysroot/System/Library/Models/stories260K.gguf",
                    "sysroot/System/Library/Models/README.txt",
                ))
                sample = Path("examples/drivers/pci_identity")
                files.update(sample / asset for asset in (
                    "Cargo.toml", "Cargo.lock", "Info.conf", "build.sh", "link.ld",
                    "src/main.rs", "README.md",
                ))
                # Include the offline video provider while it is under development.
                files.add(Path("cmake/Video.cmake"))
                files.add(Path("third_party/ffmpeg/ffmpeg-8.1.4.tar.xz"))
                files.add(Path("third_party/ffmpeg/COPYING.LGPLv2.1"))
                for path in (repo / "libs/libvideo").iterdir():
                    if path.suffix in (".c", ".h", ".sh", ".ld", ".map"):
                        files.add(path.relative_to(repo))
            for path in sorted(files):
                src = repo / path
                # Filesystem links inside the tree can be materialized for
                # exFAT, which has no native POSIX symlink metadata.
                if src.is_symlink() and src.resolve().is_relative_to(repo) and src.is_file():
                    src = src.resolve()
                if src.is_file() or src.is_symlink():
                    archive.add(src, str(Path(name) / path), recursive=False)
        # Cargo's public crates.io sparse cache only. Never copy credentials,
        # other registries or the user's Cargo configuration.
        home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
        for part in ["index", "cache"]:
            cache = home / "registry" / part / "index.crates.io-1949cf8c6b5b557f"
            archive.add(cache, str("cargo" / cache.relative_to(home)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sysroot", type=Path)
    parser.add_argument("--corefs", type=Path, default=REPO.parent / "corefs")
    parser.add_argument("--toolchain", default="nightly-2026-06-11")
    args = parser.parse_args()
    stage(args.sysroot, args.corefs.resolve(), args.toolchain)
