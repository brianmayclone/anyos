#!/usr/bin/env python3
"""Run the native libgl named-buffer probe in a disposable anyOS guest."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import linux_gui
from run import check

ROOT = Path(__file__).resolve().parents[2]


def stage(args, work):
    build = args.build.resolve()
    root = work / "root"
    shutil.copytree(args.sysroot or build / "sysroot", root, symlinks=True)
    (work / "Cargo.toml").write_text(f"""
[package]
name = "glprobe"
version = "0.1.0"
edition = "2021"
[[bin]]
name = "glprobe"
path = {json.dumps(str(Path(__file__).resolve().with_suffix('.rs')))}
[dependencies]
anyos_std = {{ path = {json.dumps(str(ROOT / 'libs/stdlib'))} }}
libgl_client = {{ path = {json.dumps(str(ROOT / 'libs/libgl_client'))} }}
[profile.release]
panic = "abort"
[workspace]
""")
    with (args.output / "build.log").open("w") as log:
        def run(*cmd):
            subprocess.run(cmd, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, check=True)

        run("cargo", "rustc", "--release", "--manifest-path", work / "Cargo.toml",
            "--target-dir", work / "target", "--target", ROOT / "x86_64-anyos-user.json",
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
            "--", "-C", f"link-arg=-T{ROOT}/libs/stdlib/link.ld")
        run(build / "buildsystem/anyelf", "bin", work / "target/x86_64-anyos-user/release/glprobe.elf",
            root / "System/bin/glprobe")
        run(build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", args.kernel or build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output", work / "probe.img", "--image-size", str(args.size), "--sysroot", root)


def main():
    cli = linux_gui.parser()
    cli.description = __doc__
    cli.add_argument("--sysroot", type=Path)
    cli.add_argument("--size", type=int, default=4096, help="image size in MiB")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as directory:
        work = Path(directory)
        if not args.image:
            stage(args, work)
        with linux_gui.boot(args, args.image or work / "probe.img", fresh=True) as guest:
            result = guest.command("glprobe")
            check(b"NATIVE_NAMED_BUFFERS_PASS" in result, "missing libgl success marker")
    print("PASS native libgl named buffers")


if __name__ == "__main__":
    main()
