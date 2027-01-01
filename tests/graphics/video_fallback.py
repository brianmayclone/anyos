#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Exercise libvideo recovery with an overlay-only model and the real FFmpeg module."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tests/compat"))
from common_base import overlay
from guest_probe import build_probe
from linux_gui import boot
from run import check, guest_diagnostics


def run(args, work):
    base = args.base.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
    check((base / "sysroot/Libraries/Codecs/ffmpeg.so").is_file(), "Missing FFmpeg provider")
    args.output.mkdir(parents=True, exist_ok=True)
    anyelf = base / "buildsystem/anyelf"
    probe = build_probe(work, anyelf, HERE / "video_decode/fallback.rs", "vfallback",
                        ("dynlink", "libvideo"))
    model = work / "video_gpu.so"
    subprocess.run(["clang", "--target=x86_64-unknown-none-elf", "-ffreestanding", "-fPIC",
                    "-fno-stack-protector", "-mno-red-zone", "-O2", "-c",
                    HERE / "video_decode/fallback.c", "-o", work / "model.o"], check=True)
    subprocess.run(["ld.lld", "-shared", "-T", ROOT / "libs/libvideo/provider.ld",
                    "-Bsymbolic", "--hash-style=sysv", "--no-undefined", "-z", "max-page-size=4096",
                    "-z", "noseparate-code", "-z", "norelro", "--strip-all",
                    work / "model.o", "-o", model], check=True)
    files = [(model, "/Libraries/Codecs/video_gpu.so"), (probe, "/System/bin/vfallback")]
    clip = work / "0.mp4"
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                    "testsrc2=size=320x240:rate=25", "-frames:v", "25", "-threads", "2",
                    "-c:v", "libx264", "-bf", "2", "-g", "24", "-movflags", "+faststart", clip],
                   check=True)
    files.append((clip, "/v0"))
    disk = work / "video.qcow2"
    overlay(base, disk, files)
    with boot(args, disk, fresh=True, cpus=2) as guest:
        result = guest.command("vfallback")
        (args.output / "model.log").write_bytes(result)
        check(b"VIDEO fallback PASS" in result, "libvideo recovery failed")
    check(not guest_diagnostics(guest.log.read_bytes()), "Guest diagnostics in serial log")
    print("PASS model recovery with FFmpeg on standard VGA")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--base", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    with tempfile.TemporaryDirectory() as tmp:
        run(cli.parse_args(), Path(tmp))
