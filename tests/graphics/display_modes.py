#!/usr/bin/env python3
"""Exercise displayd, real scanout sizes and live DPI in disposable KVM guests."""
import argparse
from copy import copy
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop
from compat.run import check

ROOT = Path(__file__).resolve().parents[2]
ADAPTERS = {"vga16": "VGA,vgamem_mb=16", "vga64": "VGA,vgamem_mb=64",
            "virtio": "virtio-vga,xres=1024,yres=768"}


def stage(args, work):
    build = args.build.resolve()
    root = work / "root"
    shutil.copytree(args.sysroot or build / "sysroot", root, symlinks=True)
    (work / "Cargo.toml").write_text(f"""
[package]
name = "dpitest"
version = "0.1.0"
edition = "2021"
[[bin]]
name = "dpitest"
path = {json.dumps(str(Path(__file__).resolve().with_suffix('.rs')))}
[dependencies]
anyos_std = {{ path = {json.dumps(str(ROOT / 'libs/stdlib'))} }}
libdisplay_client = {{ path = {json.dumps(str(ROOT / 'libs/libdisplay_client'))} }}
[profile.release]
panic = "abort"
[workspace]
""")
    with (args.output / "build.log").open("w") as log:
        def run(*cmd):
            subprocess.run(cmd, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, check=True)

        run("cargo", "rustc", "--release", "--manifest-path", work / "Cargo.toml",
            "--target-dir", work / "target", "--target", ROOT / "x86_64-anyos.json",
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
            "--", "-C", f"link-arg=-T{ROOT}/libs/stdlib/link.ld")
        run(build / "buildsystem/anyelf", "bin", work / "target/x86_64-anyos/release/dpitest.elf",
            root / "System/bin/dpitest")
        run(build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", args.kernel or build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output", args.image, "--image-size", "4096", "--sysroot", root)


def exercise(args, name):
    args.output = args.output / name
    devices = ["usb-ehci", "usb-tablet", ADAPTERS[name]]
    with desktop(args, vga="none", extra_devices=devices, memory_mib=3072) as (guest, mouse):
        # Maximize the initial Terminal to expose stale work area geometry.
        mouse.drag(246, 196)
        guest.enter("dpitest")
        for w, h, dpi in [(2560, 1440, 150), (2560, 1440, 175), (3840, 2160, 200),
                          (1920, 1080, 125), (1234, 1000, 125), (1024, 768, 100)]:
            rejected = w == 1234 or (name == "vga16" and w == 3840)
            marker = f"DPI {w}x{h}@{dpi} code={5 if rejected else 0}".encode()
            result = guest.wait(marker + rb"|DISPLAY_DPI_FAILED", timeout=30)
            check(result.endswith(marker), f"{name} rejected {w}x{h}@{dpi}, see {guest.log}")
            if rejected:
                continue
            time.sleep(.45)
            path = args.output / f"{w}x{h}-{dpi}.ppm"
            guest.send(f'screendump "{path}"')
            with path.open("rb") as stream:
                check(stream.readline().strip() == b"P6", "missing QEMU scanout")
                check(stream.readline().split() == [str(w).encode(), str(h).encode()],
                      f"scanout mismatch, see {path}")
            print(f"{name} {w}x{h} {dpi}%", flush=True)
        guest.wait(rb"DISPLAY_DPI_OK", timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--output", type=Path, default=ROOT / "build/display-modes")
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--sysroot", type=Path)
    parser.add_argument("--adapter", choices=ADAPTERS, action="append")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as temp:
        work = Path(temp)
        args.image = work / "guest.img"
        stage(args, work)
        for name in args.adapter or ADAPTERS:
            exercise(copy(args), name)


if __name__ == "__main__":
    main()
