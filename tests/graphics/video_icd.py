# SPDX-License-Identifier: MIT
"""Build a diagnostic Windows graphics service for the standard VGA test."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import build_windows_graphics_service as service
from run import check


def build(work, fixtures):
    work.mkdir()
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


def check_guest(guest, output, exe):
    command = "wxe run /system/bin/graphics-video.exe "
    model = guest.command(command + "/video-check")
    (output / "service-model.log").write_bytes(model)
    for name in ("avc", "hevc", "main10", "og8", "og10"):
        check(f"ICD model {name} rejected decoded=0".encode() in model, "Missing model rejection")
    check(b"PROOF" not in model, "Model claimed hardware output")
    bad = guest.command(command + "/video og8 1234:5678 bad.json", expected_status=1)
    (output / "service-reject.log").write_bytes(bad)
    check(b"VIDEO invalid ICD manifest or library path" in bad and b"PROOF" not in bad,
          "Expected path rejection")
    unknown = guest.command(command + "/video avcx 1234:5678 bad.json", expected_status=1)
    check(b"VIDEO invalid profile" in unknown and b"PROOF" not in unknown,
          "Unknown profile reached the manifest loader")
    shutil.copyfile(exe, output / "graphics-video.exe")
    shutil.copyfile(exe.parent / "virglrenderer.txt", output / "virglrenderer.txt")
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    (output / "service.sha256").write_text(f"{digest}  graphics-video.exe\n")
    print("PASS graphics service ICD model and relative path rejection", digest)
