# SPDX-License-Identifier: MIT
"""Build a diagnostic Windows graphics service for the standard VGA test."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import build_windows_graphics_service as service
from run import check


def dxva_reference(annex_b):
    """Derive short-slice records from the host's four-byte Annex B reference."""
    prefix = b"\x00\x00\x00\x01"
    if not annex_b.startswith(prefix):
        raise ValueError("Missing Annex B start code")
    slices = annex_b[len(prefix):].split(prefix)
    data = bytearray()
    controls = bytearray()
    for i, nal in enumerate(slices):
        if not nal:
            raise ValueError("Empty Annex B slice")
        start = len(data)
        data.extend(b"\x00\x00\x01")
        data.extend(nal)
        if i == len(slices) - 1:
            # Even a packet ending on the boundary gets a full padding block.
            data.extend(bytes(128 - len(data) % 128))
        controls.extend(struct.pack("<IIH", start, len(data) - start, 0))
    return data, controls


def build(work, fixtures):
    work.mkdir()
    for name in ("avc", "hevc", "main10"):
        data, controls = dxva_reference((fixtures / f"{name}.idr").read_bytes())
        (fixtures / f"{name}.dxva").write_bytes(data)
        (fixtures / f"{name}.short").write_bytes(controls)
    (work / "Cargo.toml").write_text(f'''[workspace]
[package]
name="videoicd"
edition="2021"
version="0.1.0"
[lib]
crate-type=["staticlib"]
path="{HERE / 'video_icd/main.rs'}"
[dependencies]
ash={{version="=0.38.0",default-features=false}}
libvideo_gpu={{path="{ROOT / 'libs/libvideo_gpu'}"}}
[profile.release]
panic="abort"
opt-level="s"
''')
    target = "x86_64-pc-windows-msvc"
    env = dict(os.environ, VIDEO_FIXTURES=str(fixtures),
               RUSTFLAGS=f"--remap-path-prefix={ROOT}=/src --remap-path-prefix={Path.home()}=/home/build --remap-path-prefix={work}=/fixtures")
    subprocess.run(["cargo", "build", "--release", "--offline", "--target", target,
                    "--manifest-path", work / "Cargo.toml", "--target-dir", work / "target",
                    "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem"],
                   check=True, cwd=ROOT, env=env)
    service.program(service.compiler(), 4, work, work,
                    video_probe=work / "target" / target / "release/videoicd.lib",
                    local_source=os.environ.get("ANYOS_VIRGL_SOURCE"))
    return work / "graphics-service.exe"


def cpu_fixture(work):
    """Only for the private overlay. Never package this DLL with the probe."""
    dll = work / "cpu.dll"
    manifest = work / "cpu.json"
    subprocess.run([*service.compiler(), "-shared", "-static", "-O2", "-s",
                    "-I", work / "virglrenderer/src/venus", HERE / "video_icd/cpu.c",
                    "-o", dll], check=True)
    manifest.write_text(json.dumps({"file_format_version": "1.0.0", "ICD": {
        "library_path": r".\cpu.dll", "api_version": "1.3.0"}}))
    return [(path, "/System/var/wxe/drive_c/video-test/" + path.name) for path in (manifest, dll)]


def check_guest(guest, output, exe):
    command = "wxe run /system/bin/graphics-video.exe "
    model = guest.command(command + "/video-check")
    (output / "service-model.log").write_bytes(model)
    for name in ("avc", "hevc", "main10", "og8", "og10", "avcp"):
        check(f"ICD model {name} rejected decoded=0".encode() in model, "Missing model rejection")
    for name in ("avc", "hevc", "main10"):
        marker = f"ICD model {name} DXVA bytes=matched controls=matched decoded=0"
        check(marker.encode() in model, f"Missing DXVA packet comparison for {name}")
    check(b"ICD model avcp gap rejected before enumeration" in model, "Missing AVC gap rejection")
    check(b"PROOF" not in model, "Model claimed hardware output")
    bad = guest.command(command + "/video og8 1234:5678 bad.json", expected_status=1)
    (output / "service-reject.log").write_bytes(bad)
    check(b"VIDEO invalid ICD manifest or library path" in bad and b"PROOF" not in bad,
          "Expected path rejection")
    unknown = guest.command(command + "/video avcx 1234:5678 bad.json", expected_status=1)
    check(b"VIDEO invalid profile" in unknown and b"PROOF" not in unknown,
          "Unknown profile reached the manifest loader")
    for name in ("avc", "og10", "avcp"):
        result = guest.command(command + f"/video {name} 1234:5678 C:/video-test/cpu.json",
                               expected_status=1)
        (output / f"service-cpu-{name}.log").write_bytes(result)
        check(f"ICD {name} selected 1234:5678".encode() in result
              and b"VIDEO fixture CPU inspected and instance destroyed" in result
              and b"ICD FAIL no matching hardware adapter" in result and b"PROOF" not in result,
              f"{name} did not reject and release the CPU through the manifest loader")
    print("PASS service manifest, ICD negotiation, matching CPU rejection and cleanup")
    shutil.copyfile(exe, output / "graphics-video.exe")
    shutil.copyfile(exe.parent / "virglrenderer.txt", output / "virglrenderer.txt")
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    (output / "service.sha256").write_text(f"{digest}  graphics-video.exe\n")
    print("PASS graphics service ICD model and relative path rejection", digest)
