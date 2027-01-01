#!/usr/bin/env python3
"""Build a reproducible update payload. The publisher separately signs its manifest."""

import argparse
import hashlib
from contextlib import nullcontext
from pathlib import Path
import re
import sys


# Packaging may be run independently against an older staging directory.
RETIRED_BUNDLES = {"ASL Manager.app", "ASL Console.app", "Installer.app", "VM Manager.app", "anyOS Code.app"}
RETIRED_PROGRAMS = {"aslctl", "asld", "aslconsoled", "aslfsd", "aslnetd", "aslobsd"}


# CMake leaves out parts whose tools are missing. A release needs them all.
PARTS = (
    *(f"System/share/wxe/{name}.dll" for name in (
        "d3d9", "d3d9_64", "d3d11", "vulkan", "vulkan_card", "d3d11_32", "dxgi_32", "vulkan_32", "d3d12", "d3d12core",
        "opengl32", "wxe_gallium_wgl", "opengl32_32", "wxe_gallium_wgl_32")),
    "System/share/licenses/mesa/opengl.rst",
    "System/share/licenses/mesa/opengl_32.rst",
    "System/share/lxe/vulkan/libvulkan_anyos.so",
    *(f"System/share/lxe/helpers/{name}" for name in (
        "lxe-user", "aos", "lxe-tray", "lxe-tray-session", "lxe-sound", "lxe-secrets", "lxe-grid", "libnss_lxe.so.2",
        "org.freedesktop.secrets.service", "libasound_module_pcm_anyos.so", "52-anyos-fonts.conf",
        "xdg-open", "anyos-browser.desktop", "anyos-installer.desktop", "mimeapps.list")),
    "System/bin/graphics-service",
    "System/mxe/bin/mxe-host",
    "System/share/axe/android.list",
    "System/Drivers/modules/amdgpu.mod",
    "Libraries/libvulkan.so",
)


# An installed system has 31 MiB for its boot files, and an update keeps the
# running kernel until the new one is complete: two have to fit, plus the
# reserve of bin/sysupdate/src/transaction.rs. A bigger one could not be
# installed any more, and only the next release would show it.
KERNEL_LIMIT = 15 * 1024 * 1024


LOADER = "System/Boot/bootx64.efi"


def complete(root):
    """Stop instead of publishing a system without one of its parts."""
    missing = [name for name in PARTS if not (root / name).is_file() or not (root / name).stat().st_size]
    if missing:
        raise SystemExit("The system lacks " + ", ".join(missing))


def package(root, kernel, dest, version, *, loader=None, manifest_only=False):
    if not re.fullmatch(
        r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version
    ):
        raise ValueError("Invalid version")
    files = []
    for tree in ("Applications", "Libraries", "System"):
        for path in (root / tree).rglob("*"):
            rel = path.relative_to(root)
            if tree == "Applications" and rel.parts[1] in RETIRED_BUNDLES:
                continue
            if rel.parent == Path("System/bin") and rel.name in RETIRED_PROGRAMS:
                continue
            if (
                path.is_symlink()
                or not path.is_file()
                or any(p.startswith(".") for p in rel.parts)
            ):
                continue
            if tree == "System" and rel.parts[1] in {
                "etc",
                "users",
                "settings",
                "var",
                "sysdb",
                "env",
                "krnl64",
                "kernel.bin",
            }:
                continue
            if tree == "Libraries" and rel.parts[1] == "sources":
                continue
            name = "/" + rel.as_posix()
            if (
                not name.isascii()
                or not name.isprintable()
                or len(name) > 232
                or "\\" in name
            ):
                raise ValueError(f"Unrepresentable path {name!r}")
            files.append((name, path))
    # The installer reads which release is on a disk. Its own medium has the file.
    if not (root / "System/version").exists():
        files.append(("/System/version", (version + "\n").encode("ascii")))
    # init puts it on the boot volume (libs/libupdate/src/loader.rs).
    if loader and not (root / LOADER).exists():
        files.append((f"/{LOADER}", loader))
    files.sort(key=lambda file: file[0])
    files.append(("/System/krnl64", kernel))
    dest.mkdir(exist_ok=True, parents=True)
    records = []
    names = set()
    payload = nullcontext(None) if manifest_only else (dest / "anyos-x86_64.payload").open("wb")
    size = 0
    with payload as target:
        for name, path in files:
            if name.lower() in names:
                raise ValueError(f"Case collision for {name}")
            names.add(name.lower())
            content = path if isinstance(path, bytes) else path.read_bytes()
            records.append(
                f"{hashlib.sha256(content).hexdigest()}\t{len(content)}\t{name}\n"
            )
            size += len(content)
            if target is not None:
                target.write(content)
    if kernel.stat().st_size > KERNEL_LIMIT:
        raise ValueError(f"The kernel has {kernel.stat().st_size} bytes, updates only have room for {KERNEL_LIMIT}")
    if size > 2**31 - 1 or not kernel.stat().st_size:
        raise ValueError("Invalid payload size or missing kernel")
    retired = root / "System/retired-files"
    if retired.exists():
        lines = [line for line in retired.read_text("ascii").splitlines() if not line.startswith("#")]
        back = sorted({line.split("\t")[2] for line in lines if line.split("\t")[2].lower() in names})
        if back:
            raise ValueError(f"The system would remove its own files, run scripts/retired_files.py: {back[:5]}")
    header = f"ANYOS-1\tx86_64\t{version}\t{size}\n"
    if len(files) > 8192:
        raise ValueError("Too many files for the system updater")
    manifest = "update.manifest" if manifest_only else "anyos-x86_64.manifest"
    (dest / manifest).write_bytes(
        (header + "".join(records)).encode("ascii")
    )
    print(f"Packaged {len(files)} files ({size} bytes) for anyOS {version}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--check"]:  # --check ROOT: only look for missing parts
        complete(Path(sys.argv[2]))
        sys.exit()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--incomplete", action="store_true", help="for tests: do not look for missing parts")
    for name in ("root", "kernel", "dest"):
        parser.add_argument(name, type=Path)
    parser.add_argument("version")
    args = parser.parse_args()
    # The build leaves the boot loader next to the system.
    loader = args.root.resolve().parent / "bootx64.efi"
    if not args.incomplete:
        complete(args.root)
        if not loader.is_file():
            raise SystemExit(f"The boot loader {loader} is missing")
    package(args.root, args.kernel, args.dest, args.version, loader=loader if loader.is_file() else None)
