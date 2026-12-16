#!/usr/bin/env python3
"""Exercise the actual tray with a synthetic radio in a disposable guest."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
from compat.desktop import desktop, options
from compat.run import check


def stage(build, work):
    target = build / "netmon-test"
    root = work / "sysroot"
    image = work / "test.img"
    env = os.environ.copy()
    env.update(RUSTFLAGS="--cfg netmon_test_radio", ANYOS_VERSION=(ROOT / "VERSION").read_text().strip())
    subprocess.run(["cargo", "build", "--locked", "--offline", "--quiet", "--release",
                    "-p", "netmon", "--target", ROOT / "x86_64-anyos-user.json",
                    "--target-dir", target, "-Zbuild-std=core,alloc",
                    "-Zbuild-std-features=compiler-builtins-mem"], cwd=ROOT, env=env, check=True)
    shutil.copytree(build / "sysroot", root, symlinks=True)
    check(not (root / "System").is_symlink(), "unexpected System link")
    binary = root / "System/netmon"
    check(b"NETMON_TEST" not in binary.read_bytes(), "test fixture present in production")
    binary.unlink()
    subprocess.run([build / "buildsystem/anyelf", "bin",
                    target / "x86_64-anyos-user/release/netmon.elf", binary], check=True)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                    build / "bootx64.efi", "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", image, "--image-size", "4096", "--sysroot", root],
                   check=True, stdout=subprocess.DEVNULL)
    return image


def verify(guest, mouse):
    def shot(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"guest-{name}.png")) as im:
            return im.convert("RGB")

    guest.enter("/system/wifimon")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=320x412", 12)
    menu = shot("networks")
    mouse.drag(840, 314)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=320x286", 5)
    for ch in "test1234":
        guest.key(ch)
    prompt = shot("prompt")
    # All eight glyphs must be the same dot, irrespective of the input.
    dots = [prompt.crop((725 + i*9, 171, 730 + i*9, 176)).tobytes() for i in range(8)]
    check(len(set(dots)) == 1 and max(dots[0]) - min(dots[0]) > 75, "mask dots missing")
    guest.key("ret")
    guest.wait(rb"NETMON_TEST confirmed #1", 6)
    guest.wait(rb"NETMON_TEST link lost", 15)
    guest.wait(rb"NETMON_TEST confirmed #2", 12)
    joined = shot("rejoined")
    check(menu.crop((716, 220, 990, 254)).tobytes() != joined.crop((716, 220, 990, 254)).tobytes(),
          "active network did not move to top")
    mouse.drag(840, 234)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=320x332", 5)
    shot("saved")
    mouse.drag(905, 282)
    guest.wait(rb"NETMON_TEST disconnected", 5)
    # Force another scan. A manual disconnect must suppress auto-join.
    mouse.drag(975, 199)
    guest.wait(rb"NETMON_TEST scanning", 5)
    time.sleep(2)
    shot("disconnected")
    trace = guest.log.read_bytes()
    check(trace.count(b"NETMON_TEST association requested") == 2, "unexpected reconnect")
    check(b"test1234" not in trace, "input echoed in log")
    print("PASS masked input, successful association, automatic recovery and manual disconnect")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/wifi-tray")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        args.image = stage(ROOT / "build", Path(work))
        with desktop(args) as pair:
            verify(*pair)
