#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build a private DXVK video provider and verify its output views in WXE."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
MESA = HERE.parents[1] / "scripts/wxe-mesa"
sys.path.insert(0, str(HERE.parent / "compat"))
import common_base
import linux_gui
from run import check, guest_diagnostics

PREFIX = "x86_64-w64-mingw32-"
ARCHIVES = {
    "dxvk-2.7.1.tar.gz": ".",
    "vulkan-headers-234c4b73.tar.gz": "include/vulkan",
    "spirv-headers-8b246ff7.tar.gz": "include/spirv",
    "libdisplay-info-275e6459.tar.gz": "subprojects/libdisplay-info",
}


def importer(work):
    manifest = work / "Cargo.toml"
    manifest.write_text(f"""[workspace]
[package]
name="dxva_import"
version="0.1.0"
edition="2021"
[lib]
crate-type=["staticlib"]
path="{HERE / 'video_dxvk_import.rs'}"
[dependencies]
libvideo_gpu={{path="{HERE.parents[1] / 'libs/libvideo_gpu'}"}}
[profile.release]
panic="abort"
opt-level="s"
""")
    target = "x86_64-pc-windows-gnu"
    subprocess.run(["cargo", "build", "--release", "--offline", "--target", target,
                    "--manifest-path", manifest, "--target-dir", work / "target",
                    "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem"],
                   check=True, cwd=HERE.parents[1])
    return work / "target" / target / "release/libdxva_import.a"


def fixture(output):
    from video_icd import avc_picture_reference, dxva_reference
    from video_samples import samples
    with tempfile.TemporaryDirectory(dir=output) as temp:
        path = Path(temp)
        samples(path)
        picture = avc_picture_reference(path / "avc.mp4")
        data, controls = dxva_reference((path / "avc.idr").read_bytes())
        arrays = {"picture": picture, "matrix": bytes([16]) * 224,
                  "short": controls, "bytes": data}
        (output / "dxva_fixture.h").write_text("".join(
            "static const unsigned char avc_" + name + "[] = {" +
            ",".join(map(str, buf)) + "};\n" for name, buf in arrays.items()))


def provider(work, output):
    # Use the same pinned archives as the full provider, without downloading
    # anything or touching the shared Mesa, LLVM and Venus build directories.
    home = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache")
    cache = Path(os.environ.get("ANYOS_CACHE") or home / "anyos") / "wxe-d3d11"
    recipe = (MESA / "build-d3d11.sh").read_text()
    hashes = dict(re.findall(r"^fetch (\S+) ([a-f0-9]{64}) ", recipe, re.M))
    key = hashlib.sha256()
    for name in ARCHIVES:
        digest = hashlib.sha256((cache / name).read_bytes()).hexdigest()
        check(digest == hashes.get(name), f"Invalid or unpinned archive {name}")
        key.update(digest.encode())

    env = os.environ.copy()
    # windres runs the compiler under its short name.
    tools = work / "bin"
    tools.mkdir(exist_ok=True)
    for name in ("gcc", "g++"):
        compiler = shutil.which(PREFIX + name + "-posix")
        check(compiler, f"Missing {PREFIX}{name}-posix")
        key.update(subprocess.check_output([compiler, "--version"]))
        link = tools / (PREFIX + name)
        if link.is_symlink():
            link.unlink()
        link.symlink_to(Path(compiler).absolute())
    env["PATH"] = str(tools) + os.pathsep + env["PATH"]

    patches = (MESA / "dxvk.patch", MESA / "dxvk-video.patch", MESA / "dxvk-video-submit.patch")
    cross = MESA / "mingw64.ini"
    for path in (*patches, cross, MESA / "dxvk-video-decoder.h"):
        key.update(hashlib.sha256(path.read_bytes()).digest())
    private = work / key.hexdigest()[:20]
    private.mkdir(exist_ok=True)
    src = private / "dxvk"
    build = private / "d3d11"
    if not src.exists():
        with tempfile.TemporaryDirectory(dir=private) as tmp:
            tree = Path(tmp) / "src"
            for name, folder in ARCHIVES.items():
                dest = tree / folder
                dest.mkdir(parents=True, exist_ok=True)
                subprocess.run(["tar", "-xf", cache / name, "--strip-components=1",
                                "-C", dest], check=True)
            for patch in patches:
                subprocess.run(["patch", "--batch", "--fuzz=0", "-p1", "-d", tree,
                                "-i", patch], check=True)
            shutil.copyfile(MESA / "dxvk-video-decoder.h", tree / "src/d3d11/dxvk-video-decoder.h")
            tree.rename(src)
    archive = importer(work)
    destination = src / "src/d3d11/libdxva_import.a"
    if not destination.exists() or destination.read_bytes() != archive.read_bytes():
        shutil.copyfile(archive, destination)
    if not (build / "build.ninja").exists():
        subprocess.run(["meson", "setup", build, src, "--cross-file", cross,
                        "--buildtype=release", "--wrap-mode=nodownload", "-Denable_d3d8=false",
                        "-Denable_d3d9=false", "-Denable_d3d10=false"], env=env, check=True)
    target = "src/d3d11/d3d11.dll"
    subprocess.run(["ninja", "-C", build, "-j", os.environ.get("JOBS") or "4", target],
                   env=env, check=True)
    stripped = private / "wxe-d3d11.dll"
    subprocess.run([PREFIX + "strip", "-o", stripped, build / target], env=env, check=True)
    # place_dll chooses the base by staging name. WXE links this library
    # into System32 under the name wxe-d3d11.dll during provider setup.
    dll = output / "d3d11.dll"
    subprocess.run([sys.executable, MESA / "place_dll.py", stripped, dll], check=True)
    return dll


def run(args):
    check(not os.environ.get("GUEST_SCREEN"), "Unset GUEST_SCREEN for standard VGA")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex 3/DXVK video output views")
    base = args.base.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    print("VM base", manifest["commit"], manifest["sha256"], flush=True)
    output = args.output.resolve()
    args.output = output
    output.mkdir(parents=True, exist_ok=True)
    work = Path(os.environ.get("DXVK_VIDEO_WORK") or output / "private").resolve()
    work.mkdir(parents=True, exist_ok=True)
    with (work / ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        dll = provider(work, output)
    fixture(output)
    probe = output / "vdxvk.exe"
    subprocess.run([PREFIX + "gcc-posix", "-O2", "-I", output, HERE / "video_dxvk.c", "-o", probe,
                    "-ld3d11", "-ldxgi", "-luuid", "-static"], check=True)
    evidence = {"base": manifest["commit"], "image": manifest["sha256"]}
    for path in (dll, probe, MESA / "dxvk-video.patch", MESA / "dxvk-video-submit.patch",
                 MESA / "dxvk-video-decoder.h", output / "dxva_fixture.h"):
        evidence[path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
    (output / "inputs.json").write_text(json.dumps(evidence, indent=2) + "\n")

    with tempfile.TemporaryDirectory(dir=output) as temp:
        disk = Path(temp) / "video.qcow2"
        common_base.overlay(base, disk, [(dll, "/System/share/wxe/d3d11.dll"),
                                         (probe, "/System/bin/vdxvk.exe")])
        with linux_gui.boot(args, disk, fresh=True, cpus=2) as guest:
            setup = guest.command("wxe setup", expected_status=0)
            (output / "setup.log").write_bytes(setup)
            result = guest.command("wxe run /system/bin/vdxvk.exe", expected_status=0)
            (output / "dxvk.log").write_bytes(result)
        errors = guest_diagnostics(guest.log.read_bytes())
        check(not errors, f"Guest diagnostics {errors!r}")
    marker = b"VIDEO DXVK output view PASS decoded=0"
    check(marker in result and b"decoded=1" not in result, "Missing DXVK output view proof")
    check(result.count(b"VIDEO DXVK AVC import accepted decoded=0") == 2
          and result.count(b"VIDEO DXVK AVC import rejected decoded=0") == 1
          and b"VIDEO DXVK AVC buffers PASS decoded=0" in result,
          "Missing AVC import, rejection or recovery")
    print(marker.decode(), flush=True)
    print("VIDEO DXVK AVC buffers PASS accepted=2 rejected=1 decoded=0", flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--base", type=Path, default=common_base.ROOT / "current")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    run(cli.parse_args())
