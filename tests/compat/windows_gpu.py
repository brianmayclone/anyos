#!/usr/bin/env python3
"""Check Win64 Direct2D software fallback and optional native compute readback."""
import argparse
import fcntl
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from linux_gui import boot
from run import stage_log_control, check, stage_image

HERE = Path(__file__).resolve().parent


def stage(root, disk, build):
    shutil.copytree(build / "sysroot", root, symlinks=True)
    stage_log_control(root, disk.parent, "wxetrace", 3)
    for script, binary in (("build-pe.sh", "hello.exe"), ("build-pe32.sh", "i386.exe")):
        subprocess.run([HERE / script, root / "System/bin" / binary], check=True)
    with (disk.parent / "stage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "4096", "--sysroot", root],
                       stdout=log, stderr=subprocess.STDOUT, check=True)


def verify(args, disk, gpu):
    config = argparse.Namespace(**vars(args))
    config.output = args.output / ("compute" if gpu else "fallback")
    config.output.mkdir()
    config.host_gpu = gpu
    with boot(config, disk, fresh=True) as guest:
        guest.command("wxetrace")
        guest.command("wxe setup")
        if gpu:
            info = guest.command("gpuinfo --grid", 120)
            check(b"Grid test passed words=524352 guard=ok" in info,
                  "native compute readback failed")
        else:
            check(b"Compute grid-u32=false" in guest.command("gpuinfo"),
                  "expected a display without compute support")
        out = guest.command("wxe run /system/bin/hello.exe", 120)
        check(re.search(rb"wxe run: process \d+ exited with 37", out), "Win64 pixel check failed")
        check(b"D3D_CPU_OK" in out and (b"D3D_GPU_OK" in out) == bool(gpu),
              "D3D11 texture readback or driver selection failed")
        check(b"wxe svc 0x015f" in out, "no WXE fill requests observed")
        check((b"WXE: GPU_FILL readback complete" in out) == bool(gpu),
              "unexpected kernel GPU fill result")
        mode = "swapgpu" if gpu else "swap"
        presented = guest.command("wxe run /system/bin/hello.exe " + mode, 120)
        check(re.search(rb"wxe run: process \d+ exited with 38", presented),
              "Win64 swap chain window readback or resize failed")
        print("PASS Win64 surface pixels and padding", "compute" if gpu else "software fallback")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--host-gpu", help="also test shared GPU compute using this host adapter")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        with (args.build / ".guest-verify.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            disk = stage_image(Path(work), stage, args.build.resolve())
        verify(args, disk, None)
        if args.host_gpu:
            verify(args, disk, args.host_gpu)


if __name__ == "__main__":
    main()
