#!/usr/bin/env python3
"""Exercise the actual tray with a synthetic radio in a disposable guest."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests"))
sys.path.insert(0, str(ROOT / "tests/compat"))
from compat.desktop import Mouse, options
from common_base import overlay
from linux_gui import boot
from overlay_files import inject_esp_kernel
from compat.run import check


def stage(build, work, kernel):
    target = build / "netmon-test"
    image = work / "test.qcow2"
    env = os.environ.copy()
    env.update(RUSTFLAGS="--cfg netmon_test_radio", ANYOS_VERSION=(ROOT / "VERSION").read_text().strip())
    subprocess.run(["cargo", "build", "--locked", "--offline", "--quiet", "--release",
                    "-p", "netmon", "--target", ROOT / "x86_64-anyos-user.json",
                    "--target-dir", target, "-Zbuild-std=core,alloc",
                    "-Zbuild-std-features=compiler-builtins-mem"], cwd=ROOT, env=env, check=True)
    binary = work / "netmon"
    subprocess.run([build / "buildsystem/anyelf", "bin",
                    target / "x86_64-anyos-user/release/netmon.elf", binary], check=True)
    base = build / "common-base/current"
    files = [(binary, "/System/netmon")]
    if kernel:
        files.append((kernel.resolve(), "/System/kernel.bin"))
    overlay(base, image, files)
    if kernel:
        inject_esp_kernel(base / "anyos-uefi.img", image, kernel.resolve())
    return image


def verify(guest, mouse):
    def shot(name):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as im:
            return im.convert("RGB")

    # The first scan is empty. Do not trigger a scan by opening the tray.
    guest.wait(rb"NETMON_TEST networks visible", 42)
    trace = guest.log.read_bytes()
    check(b"NETMON_TEST empty scan" in trace, "first scan was not empty")
    check(trace.count(b"NETMON_TEST scanning") == 2, "unexpected background scan count")
    print("PASS rediscovery after empty startup scan with closed tray", flush=True)
    def symbol(frame):
        # The network item is adjacent to the clock in this desktop fixture.
        x = frame.width - 78
        return frame.crop((x - 9, 3, x + 9, 21)).tobytes()

    wired = symbol(shot("wired"))
    guest.send("set_link n0 off")
    time.sleep(3)
    offline = symbol(shot("offline"))
    check(offline != wired, "link loss did not change the tray icon")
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
    disconnected = symbol(shot("disconnected"))
    check(symbol(joined) not in (offline, wired), "missing Wi-Fi icon")
    check(disconnected == offline, "disconnect did not restore the offline icon")
    guest.send("set_link n0 on")
    time.sleep(3)
    check(symbol(shot("restored")) == wired, "missing Ethernet icon after reconnect")
    print("PASS Ethernet, offline, Wi-Fi, offline and Ethernet tray icons")
    trace = guest.log.read_bytes()
    check(trace.count(b"NETMON_TEST association requested") == 2, "unexpected reconnect")
    check(b"test1234" not in trace, "input echoed in log")
    print("PASS masked input, successful association, automatic recovery and manual disconnect")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/wifi-tray")
    parser.add_argument("--test-kernel", type=Path, help="override the guest kernel with a flat binary")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        args.image = stage(ROOT / "build", Path(work), args.test_kernel)
        args.output.mkdir(parents=True, exist_ok=True)
        qmp = Path(work) / "qmp"
        with boot(args, args.image, fresh=True, qmp=qmp) as guest:
            verify(guest, Mouse(qmp))
