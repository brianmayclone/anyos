#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check native and WXE video decoder discovery in one standard VGA guest."""
import argparse
import hashlib
import shutil
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "compat"))
from common_base import ROOT, overlay
from guest_probe import build_probe
from linux_gui import boot
from run import check, guest_diagnostics
from video_samples import (avc_chain, open_gop, reference_avc_headers, reference_hevc_headers,
                           samples, wpp_samples)


def run(args, work):
    check(not os.environ.get("GUEST_SCREEN"), "Unset GUEST_SCREEN for standard VGA")
    base = args.base.resolve(strict=True)
    commit = json.loads((base / "manifest.json").read_text())["commit"]
    print("Baseline", commit, flush=True)
    native = build_probe(work, base / "buildsystem/anyelf", HERE / "video_decode/main.rs",
                         "videodecode", libraries=("libvideo_gpu",))
    binary = native.read_bytes()
    check(b"upload=ready" in binary, "Native probe lacks the input upload path")
    check(b"vkUpdateVideoSessionParametersKHR" in binary and b"vkCreateVideoSessionParametersKHR" in binary,
          "Native probe lacks session parameter setup")
    windows = work / "video11.exe"
    output_model = work / "voutput.exe"
    subprocess.run(["bash", HERE / "build-windows-video.sh", windows, output_model], check=True, cwd=HERE)
    disk = work / "video.qcow2"
    files, geometry = samples(work)
    parser_only = wpp_samples(work)
    clips = avc_chain(work) + open_gop(work)
    pps, sps = reference_avc_headers(work / "avc.mp4")
    pps_line = "VIDEO PPS avc cabac={} transform8={} qp={} chroma={} second={}".format(*pps)
    sps_line = ("VIDEO AVC SPS level={} refs={} frame={} poc={} right={} bottom={} "
                "tick={} scale={} reorder={} buffer={}").format(*sps)
    hevc_lines = [
        ("VIDEO HEVC {} profile={} depth={} buffer={} reorder={} poc={} min={} diff={} "
         "tick={} scale={} qp={} weighted={}").format(name, *reference_hevc_headers(work / f"{name}.mp4"))
        for name in ("hevc", "main10")
    ]
    extra = [(output_model, "/System/bin/voutput.exe")]
    if args.service:
        import video_icd
        diagnostic = video_icd.build(work / "service", work)
        extra.extend(video_icd.cpu_fixture(diagnostic.parent))
        extra.append((diagnostic, "/System/bin/graphics-video.exe"))
    overlay(base, disk, [*extra, (native, "/System/bin/videodecode"), (windows, "/System/bin/video11.exe"),
                         *files, *parser_only, *clips])
    args.output.mkdir(parents=True, exist_ok=True)
    with boot(args, disk, fresh=True, cpus=2) as guest:
        inventory = guest.command("videodecode --samples")
        (args.output / "native.log").write_bytes(inventory)
        for name in ("avc", "hevc", "main10", "avcp", "og8", "og10"):
            rejected = guest.command(f"videodecode --verify-{name} 10005:0001", expected_status=1)
            (args.output / f"{name}-negative.log").write_bytes(rejected)
            check(f"PROOF {name} error=no matching hardware adapter decoded=0".encode() in rejected
                  and f"PROOF {name} FAIL".encode() in rejected
                  and b"decoded=1" not in rejected and b" PASS" not in rejected,
                  f"{name} submission did not reject software")
        guest.command("wxe setup")
        if args.service:
            video_icd.check_guest(guest, args.output, diagnostic)
        model = guest.command("wxe run /system/bin/voutput.exe")
        (args.output / "output-model.log").write_bytes(model)
        check(b"VIDEO11 array model PASS decoded=0" in model, "Missing D3D11 array readback model")
        check(b"VIDEO11 AVC replay model PASS decoded=0" in model, "Missing AVC replay check")
        check(b"VIDEO11 HEVC array and P010 pitch model PASS decoded=0" in model,
              "Missing HEVC reference, array or P010 pitch check")
        check(b"VIDEO11 adapter model PASS decoded=0" in model, "Missing DXGI identity model")
        check(b"VIDEO11 clear configuration model PASS decoded=0" in model, "Missing D3D11 config model")
        check(b"VIDEO11 submission diagnostics PASS combined=preserved decoded=0" in model,
              "Missing D3D11 submission and cleanup error checks")
        check(b"VIDEO11 submission model PASS decoded=0" in model, "Missing D3D11 submission model")
        check(b"VIDEO11 readback model PASS decoded=0" in model, "Missing D3D11 readback model")
        check(b"VIDEO11 output model PASS decoded=0" in model, "Missing D3D11 output view model")
        d3d = guest.command("wxe run /system/bin/video11.exe", expected_status=1)
        (args.output / "wxe.log").write_bytes(d3d)
    check(b"VIDEO packet test passed profiles=3 slices=2 aligned=96 end-markers=2" in inventory,
          "Guest did not verify AVC and HEVC packet layout")
    check(b"VIDEO AVC chain frames=19 wraps=1 decoded=0" in inventory,
          "Missing AVC reference chain and frame number wrap check")
    check(b"VIDEO AVC staging frames=19 modes=2 omitted=rejected decoded=0" in inventory,
          "Missing AVC staging and omitted transfer checks")
    check(b"VIDEO AVC queue frames=19 modes=2 decoded=0" in inventory,
          "Missing AVC queue completion, timeout and readback failure checks")
    for name in ("og8", "og10"):
        marker = f"VIDEO GOP {name} continuous=0 seek=3 eos=3 decoded=0".encode("ascii")
        check(marker in inventory, f"Missing open GOP output check for {name}")
        order = f"VIDEO order {name} continuous=13 seek=5 eos=10 decoded=0".encode("ascii")
        check(any(line.endswith(order) for line in inventory.splitlines()),
              f"Missing open GOP presentation order check for {name}")
        comparison = f"VIDEO comparison model {name} frames=13 samples={13 * 128 * 96 * 3 // 2} decoded=0"
        check(comparison.encode("ascii") in inventory, f"Missing HEVC clip comparison for {name}")
        check(f"VIDEO DXVA HEVC {name} refs=matched decoded=0".encode() in inventory,
              f"Missing DXVA reference table check for {name}")
        staging = f"VIDEO staging model {name} frames=13 decoded=0".encode("ascii")
        check(staging in inventory, f"Missing HEVC staged comparison for {name}")
        coincident = f"VIDEO coincident model {name} frames=13 decoded=0".encode("ascii")
        check(coincident in inventory, f"Missing HEVC coincident comparison for {name}")
        queue = f"VIDEO queue model {name} consumed=13 timeout=stopped decoded=0".encode("ascii")
        check(queue in inventory, f"Missing HEVC queue model for {name}")
        command = f"VIDEO command model {name} pictures=13 skipped=3 scope=checked serial=checked decoded=0".encode("ascii")
        check(command in inventory, f"Missing HEVC command model for {name}")
        binding = f"VIDEO slot model {name} pictures=13 decoded=0".encode("ascii")
        check(binding in inventory, f"Missing Vulkan slot model for {name}")
        refs = f"VIDEO references {name} pictures=13 matched decoded=0".encode("ascii")
        check(any(line.endswith(refs) for line in inventory.splitlines()),
              f"Missing open GOP reference check for {name}")
    for name in ("wpp8", "wpp10"):
        marker = f"VIDEO WPP {name} 320x256 slices=1 parsed decoded=0".encode("ascii")
        check(any(line.endswith(marker) for line in inventory.splitlines()),
              f"Missing guest WPP result for {name}")
    check(b"VIDEO MP4 samples passed profiles=3 linked=3 missing-pps=rejected" in inventory,
          "Guest did not verify generated AVC High, HEVC Main and Main 10 samples")
    check(any(line.endswith(pps_line.encode("ascii")) for line in inventory.splitlines()),
          f"Guest AVC PPS differs from FFmpeg trace_headers, expected {pps_line!r}")
    check(any(line.endswith(sps_line.encode("ascii")) for line in inventory.splitlines()),
          f"Guest AVC SPS differs from FFmpeg trace_headers, expected {sps_line!r}")
    for expected in hevc_lines:
        check(any(line.endswith(expected.encode("ascii")) for line in inventory.splitlines()),
              f"Guest HEVC headers differ from FFmpeg trace_headers, expected {expected!r}")
    for name, (visible, depth) in geometry.items():
        comparison = (f"VIDEO comparison {name} source=fixture samples=17766 "
                      "corrupt=Y,U,V rejected decoded=0").encode("ascii")
        check(any(line.endswith(comparison) for line in inventory.splitlines()),
              f"Missing guest frame comparison for {name}")
        marker = f"VIDEO SPS {name} visible={visible} depth={depth}".encode("ascii")
        check(any(line.endswith(marker) for line in inventory.splitlines()),
              f"Guest SPS differs from ffprobe, expected {marker!r}")
    for profile in ("AvcHigh", "HevcMain", "HevcMain10"):
        check(f" {profile} 128x96".encode("ascii") in inventory,
              f"Missing coded extent for {profile}")
    check(b"VIDEO inventory complete" in inventory, "Native inventory did not finish")
    check(b"VIDEO unavailable" not in inventory and
          b"VIDEO skipped not an integrated or discrete GPU" in inventory,
          "Vulkan did not enumerate the software device")
    sessions = [line for line in inventory.splitlines() if b"VIDEO session=" in line]
    check(sessions and all(line.endswith(b"VIDEO session=none") for line in sessions),
          f"Expected no native decoder session on standard VGA, got {sessions!r}")
    check(b"VIDEO11 unavailable decoded=0" in d3d and b"VIDEO11 created" not in d3d,
          "Expected no Direct3D 11 decoder on standard VGA")
    check(b"VIDEO11 end of adapters" in d3d and b"VIDEO11 vendor" in d3d and
          any(marker in d3d for marker in (b"remote or software adapter skipped",
              b"unidentified or basic renderer skipped", b"WXE card path inactive or unknown")),
          "DXGI did not report a known fallback adapter")
    diagnostics = guest_diagnostics(guest.log.read_bytes())
    check(not diagnostics, f"Guest diagnostics {diagnostics!r}")
    print("PASS standard VGA reports no native or WXE decoder session")
    if args.package:
        # Keep the exact executable and fixtures tested in the guest. The
        # comparison inputs in .planes never belong to a hardware run.
        folder = args.package
        folder.mkdir(parents=True, exist_ok=False)
        sources = [native] + [path for path, _ in files if path.suffix in (".cfg", ".nal", ".yuv")]
        sources.extend(path for path, _ in clips if path.suffix in (".cfg", ".gop", ".order", ".planar"))
        hashes = []
        for source in sources:
            path = folder / source.name
            shutil.copy2(source, path)
            hashes.append(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}")
        (folder / "SHA256SUMS").write_text("\n".join(hashes) + "\n")
        print("Verified guest inputs", folder)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--service", action="store_true", help="also test the diagnostic Windows graphics service")
    cli.add_argument("--package", type=Path, help="new directory for the tested native program, IDR fixtures and AVC/HEVC clips")
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    with tempfile.TemporaryDirectory() as tmp:
        run(cli.parse_args(), Path(tmp))
