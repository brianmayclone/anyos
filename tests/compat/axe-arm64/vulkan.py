#!/usr/bin/env python3
"""Compute and draw with the Vulkan driver of the Android layer. See README.md."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import window

image = window.image
REPO = window.HERE.parents[2]
PROBE = REPO / "tests/graphics/vulkan_probe"


def build(work, ndk, glslang):
    """The probe as a program for Android, linked with its Vulkan loader."""
    for shader in ("square.comp", "triangle.vert", "triangle.frag"):
        subprocess.run([glslang, "-V", "--target-env", "vulkan1.0", "--vn", shader.replace(".", "_"),
                        "-o", work / (shader + ".h"), PROBE / shader], check=True, stdout=subprocess.DEVNULL)
    tree = work / "add/System/var/lxe/rootfs/opt/axe/tree/system/bin"
    tree.mkdir(parents=True)
    subprocess.run(["clang", "-static", "-O2", "-Wall", window.HERE / "inside.c", "-o", tree / "inside"], check=True)
    subprocess.run(["clang", "--target=aarch64-linux-android34", "--sysroot", ndk / "sysroot", "-O2", "-fPIE", "-pie",
                    "-fuse-ld=lld", "-nodefaultlibs", "-I", work, "-Dvk_icdGetInstanceProcAddr=vkGetInstanceProcAddr",
                    PROBE / "probe.c", "-lvulkan", "-lc", "-o", tree / "vulkan-probe"], check=True)


def probe(guest, work, shot):
    image.sign_in(guest)
    guest.enter("lxe run /opt/axe/tree/system/bin/inside /opt/axe/tree /system/bin/vulkan-probe 20")
    out = guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=(\d+) waiter=[1-9]", 90)
    if shot:
        guest.send(f'screendump "{shot}" -f png')
        window.time.sleep(1)
    code = re.search(rb"lxe exit: tid=\d+ parent=\d+ code=(\d+) waiter=[1-9]", out)
    if not code or code[1] != b"0":
        raise RuntimeError(f"the probe failed: {out[-600:]!r}")
    print("PASS computing and drawing with Vulkan", flush=True)


if __name__ == "__main__":
    build_dir = Path("build/arm64")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ndk", type=Path, help="toolchains/llvm/prebuilt/linux-x86_64 of the NDK")
    parser.add_argument("--glslang", default="glslangValidator")
    parser.add_argument("--kernel", type=Path, default=build_dir / "kernel.elf")
    parser.add_argument("--image", type=Path, default=build_dir / "anyos-axe.img")
    parser.add_argument("--log", type=Path, help="keep the serial log here")
    parser.add_argument("--screenshot", type=Path)
    options = parser.parse_args()
    shot = options.screenshot and options.screenshot.resolve()
    with tempfile.TemporaryDirectory(prefix="axe-vulkan-") as tmp:
        work = Path(tmp)
        build(work, options.ndk.resolve(), options.glslang)
        subprocess.run(["cp", "--sparse=always", options.image, work / "test.img"], check=True)
        size = (work / "test.img").stat().st_size >> 20
        subprocess.run([(build_dir / "tools/mkimage").resolve(), "--arm64", "--image-size", str(size), "--sysroot", "add",
                        "--output", "test.img"], cwd=work, check=True, stdout=subprocess.DEVNULL)
        try:
            image.check(work, options.kernel, lambda guest: probe(guest, work, shot), cpu="max", memory="3G")
        finally:
            if options.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", options.log)
