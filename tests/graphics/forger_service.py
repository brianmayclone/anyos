#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Forger draws through the graphics service with a Vulkan driver made for Windows (#3105).

    python3 tests/graphics/forger_service.py --disk IMAGE --service graphics-service.exe \\
        --driver vulkan.dll --as-card as_card.dll --output DIR

Takes the UEFI image of a build and leaves it unchanged. Needs FATtools, see
tests/compat/overlay_files.py. Starts two guests, one after the other:

  linux     the service of the image, a Linux program. Its picture is the one to compare with.
  windows   the service for Windows drivers, with --driver. It is a driver for the
            processor that --as-card calls a card, so libgl takes it without a setting.

Each time the log has to name the device that libgl uses, Forger has to report frames
from it, and the picture has to show the same view. This says nothing about a real card:
the numbers are those of a processor.
"""
import argparse
import json
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops, ImageStat

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
from linux_gui import boot
from overlay_files import inject
from run import check

FOLDER = "/System/var/wxe/drive_c/anyos-test/"
FPS = re.compile(rb"\[forger/fps\][^\r\n]*? fps=(\d+) hw=(\d) game=1 size=(\d+x\d+) worst=(\d+)")
BROKEN = re.compile(rb"EXCEPTION:|Thread Crash Report|PANIC|\[vulkan\] no device[^\r\n]*|\[vulkan\] [^\r\n]* failed: [^\r\n]*|"
                    rb"GPU \w+ failed, using software|Graphics service: ended, Vulkan is unavailable")
# A view that stands still: the sun barely moves, and it is a clear day.
OPTIONS = "--showcase --fps-log --seed=164 --hour=11 --day=86400 --season=1 --weather=0 --size=800x600"


def files_of(way, args, work):
    if way == "linux":
        choice = work / "gl.conf"
        # libgl leaves a driver for the processor alone unless it is told to.
        choice.write_text("vulkan\n")
        return [(choice, "/System/etc/gl.conf")]
    about, running = work / "driver.json", work / "nt.running"
    about.write_text(json.dumps({"file_format_version": "1.0.0",
                                 "ICD": {"library_path": ".\\driver.dll", "api_version": "1.3.0"}}))
    running.write_text("name=test\nvulkan=C:\\anyos-test\\driver.json\n")
    return [(args.service, "/System/bin/graphics-service.exe"), (args.as_card, FOLDER + "driver.dll"),
            (args.driver, FOLDER + "real.dll"), (about, FOLDER + "driver.json"),
            (running, "/System/Drivers/nt.test")]


def showcase_failure(line, text, hardware):
    """Check only the current Windows proof. The card runner matches the name to the PCI ID."""
    words = line.lower().replace("\\", "/").split()
    if not any(w.rsplit("/", 1)[-1] == "proof-forger.exe" for w in words):
        return ""
    cards = re.findall(rb'PROOF Forger card "([^"\r\n]+)" OpenGL', text)
    if len(cards) != 1 or re.findall(rb"PROOF Forger graphics ([^\r\n]+)", text) != cards:
        return "missing or inconsistent Forger renderer"
    if hardware and re.search(rb"llvmpipe|softpipe|swrast|swiftshader|software rasterizer", cards[0], re.I):
        return "Forger selected a software renderer"
    if re.search(rb"compositor: GPU fallback|GPU draw failed|GPU picture failed, using software", text):
        return "GPU failed during Forger"
    rates = re.findall(rb"PROOF Forger speed: median (\d+) pictures per second \((\d+) to (\d+)\), "
                       rb"slowest picture (\d+) ms, (\d+) reports", text)
    if len(rates) != 1:
        return "missing or ambiguous Forger timing"
    median_fps, low, high, worst, reports = map(int, rates[0])
    if not (low <= median_fps <= high and median_fps and worst and reports):
        return "invalid Forger timing"
    if b"PROOF Forger FAIL" in text or not re.search(rb"PROOF Forger PASS\b", text):
        return "Forger did not pass"
    if re.findall(rb"wxe run: process \d+ exited with (-?\d+)", text) != [b"0"]:
        return "Forger proof did not exit cleanly"
    return ""


def measure(guest, warm=10, seconds=16, limit=180):
    """Start Forger and watch it draw. Gives the device and the frame reports."""
    launch = guest.log.stat().st_size
    # In the background, or a Forger that hangs keeps the shell from stopping the card.
    guest.enter("/Applications/Forger.app " + OPTIONS + " &")
    guest.wait(rb"forger: showcase with [^\r\n]*--size=800x600", limit)
    guest.wait(FPS.pattern + b"|" + BROKEN.pattern, limit)
    time.sleep(warm)
    begin = guest.log.stat().st_size
    time.sleep(seconds)
    log = guest.log.read_bytes()
    guest.screenshot("forger")
    wrong = BROKEN.search(log[launch:])
    check(not wrong, f"{wrong and wrong[0].decode(errors='replace')}, see the log")
    device = re.search(rb"\[vulkan\] ([^\r\n]+)", log[launch:])
    check(device, "libgl does not use Vulkan")
    frames = FPS.findall(log[begin:])
    check(len(frames) >= seconds // 4, f"Forger reports only {len(frames)} times")
    check(all(hw == b"1" for _, hw, _, _ in frames), "libgl went back to its own renderer")
    return device[1].decode(errors="replace"), frames


def summary(device, frames):
    rates = [int(rate) for rate, *_ in frames]
    return (f"Forger on {device}, {frames[-1][2].decode()}, median {median(rates)} pictures per second "
            f"({min(rates)} to {max(rates)}), slowest {max(int(worst) for *_, worst in frames)} ms")


def play(way, args):
    """Forger in a fresh guest. Gives the device, the frame reports and the picture."""
    args.output = args.results / way
    args.output.mkdir()
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", args.disk, disk], check=True)
        inject(args.disk, disk, files_of(way, args, work))
        with boot(args, disk, fresh=True, qmp=str(work / "q"), cpus=args.cpus) as guest:
            if way == "windows":
                guest.command("wxe setup", expected_status=0)
                # The system writes nt.running anew and knows no driver here.
                guest.command("cp /System/Drivers/nt.test /System/Drivers/nt.running", expected_status=0)
            device, frames = measure(guest, args.warm, args.seconds)
            log = guest.log.read_bytes()
    started = b"Graphics service: starts with the Windows driver" in log
    check(started == (way == "windows"), f"{way}: the wrong service was started")
    check(b"the Windows driver does not work" not in log, f"{way}: the service for the processor stepped in")
    return device, frames, args.output / "verify-forger.png"


def difference(one, other):
    """Mean distance of both pictures per colour, 0 to 255. Leaves and clouds move,
    so parts of 8 by 8 pixels are compared."""
    pictures = [Image.open(path).convert("RGB") for path in (one, other)]
    check(pictures[0].size == pictures[1].size, "pictures of different size")
    small = [p.resize((p.width // 8, p.height // 8), Image.Resampling.BOX) for p in pictures]
    return sum(ImageStat.Stat(ImageChops.difference(*small)).mean) / 3


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("disk", "service", "driver", "as-card", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--only", choices=("linux", "windows"), help="one guest, without the comparison")
    parser.add_argument("--warm", type=int, default=10, help="seconds before the measurement, while the land loads")
    parser.add_argument("--seconds", type=int, default=16, help="seconds of the measurement")
    parser.add_argument("--cpus", type=int, default=8, help="the processor of the guest draws")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.disk, args.results = args.disk.resolve(strict=True), args.output.resolve()
    args.results.mkdir(parents=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Forger/Windows driver, model")
    pictures = []
    for way in (args.only,) if args.only else ("linux", "windows"):
        device, frames, picture = play(way, args)
        pictures.append(picture)
        print(f"PASS {way}: {summary(device, frames)}", flush=True)
    shades = len(Image.open(pictures[-1]).convert("RGB").resize((128, 96)).getcolors(128 * 96))
    check(shades > 1000, f"the picture has only {shades} colours")
    if len(pictures) == 2:
        distance = difference(*pictures)
        print(f"Mean difference of the pictures: {distance:.2f} of 255", flush=True)
        check(distance < 8, "Forger shows something else with the Windows driver")
        print("PASS the same view")


if __name__ == "__main__":
    main()
