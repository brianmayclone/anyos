#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Exercise libvideo recovery with an overlay-only model and the real FFmpeg module."""
import argparse
import hashlib
import json
from pathlib import Path
import re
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
    player = build_probe(work, anyelf, ROOT / "apps/videoplayer/src/main.rs", "vtest",
                         ("dynlink", "libanyui_client", "libimage_client", "libvideo"))
    model = work / "video_gpu.so"
    subprocess.run(["clang", "--target=x86_64-unknown-none-elf", "-ffreestanding", "-fPIC",
                    "-fno-stack-protector", "-mno-red-zone", "-O2", "-c",
                    HERE / "video_decode/fallback.c", "-o", work / "model.o"], check=True)
    subprocess.run(["ld.lld", "-shared", "-T", ROOT / "libs/libvideo/provider.ld",
                    "-Bsymbolic", "--hash-style=sysv", "--no-undefined", "-z", "max-page-size=4096",
                    "-z", "noseparate-code", "-z", "norelro", "--strip-all",
                    work / "model.o", "-o", model], check=True)
    files = [(model, "/Libraries/Codecs/video_gpu.so"), (probe, "/System/bin/vfallback"),
             (player, "/System/bin/vtest")]
    if args.anyui:
        ui = args.anyui.resolve(strict=True)
        print("Overlay libanyui.so SHA256", hashlib.sha256(ui.read_bytes()).hexdigest(), flush=True)
        files.append((ui, "/Libraries/libanyui.so"))
    # /v2 is the long AVC recovery case below. /v3 is smaller than the
    # observed 144x144 HEVC minimum on the hardware probe.
    clips = ((0, "libx264", 320, 240), (1, "libx265", 320, 240), (3, "libx265", 128, 96))
    for index, codec, width, height in clips:
        clip = work / f"{index}.mp4"
        extra = ["-x265-params", "pools=2:log-level=error", "-tag:v", "hvc1"] if codec == "libx265" else []
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                        f"testsrc2=size={width}x{height}:rate=25", "-frames:v", "25", "-threads", "2",
                        "-c:v", codec, "-bf", "2", "-g", "24", *extra,
                        "-movflags", "+faststart", clip], check=True)
        files.append((clip, f"/v{index}"))
    long_clip = work / "long.mp4"
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                    "testsrc2=size=320x240:rate=60", "-frames:v", "300", "-threads", "2",
                    "-c:v", "libx264", "-bf", "2", "-g", "300", "-sc_threshold", "0",
                    "-movflags", "+faststart", long_clip], check=True)
    frames = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
        "frame=key_frame", "-of", "json", long_clip]))["frames"]
    check([f["key_frame"] for f in frames] == [1] + [0] * 299, "Expected one 300-frame GOP")
    files.append((long_clip, "/v2"))
    disk = work / "video.qcow2"
    overlay(base, disk, files)
    with boot(args, disk, fresh=True, cpus=2) as guest:
        result = guest.command("vfallback")
        (args.output / "model.log").write_bytes(result)
        check(b"VIDEO fallback PASS" in result, "libvideo recovery failed")
        replay = re.search(rb"VIDEO long GOP pending=(\d+) matched=20", result)
        check(replay and int(replay[1]) >= 18, "Missing incremental long GOP recovery")
        print(replay[0].decode(), flush=True)
        check(b"VIDEO replay seek matched=20" in result, "Seek failed during partial recovery")
        check(b"VIDEO small HEVC matched=25" in result, "Missing small HEVC fallback comparison")
        for index, _, width, height in clips:
            result = guest.command(f"vtest --bench /v{index}")
            (args.output / f"player{index}.log").write_bytes(result)
            match = re.search(rb"VIDEO_OK frames=(\d+) dropped=(\d+) elapsed_ms=\d+ decoded=25 "
                              + f"width={width} height={height} ".encode()
                              + rb"fps_milli=25000 duration_ms=1000 last_pts_ms=960 ", result)
            check(match and int(match[1]) > 0 and int(match[1]) + int(match[2]) == 25
                  and b"VIDEO_ERROR" not in result, f"Player failed for v{index}")
            print(match[0].decode(), flush=True)
    check(not guest_diagnostics(guest.log.read_bytes()), "Guest diagnostics in serial log")
    print("PASS model recovery and FFmpeg playback on standard VGA")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--base", type=Path, required=True)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, help="matching libanyui.so if the baseline UI ABI is older")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    with tempfile.TemporaryDirectory() as tmp:
        run(cli.parse_args(), Path(tmp))
