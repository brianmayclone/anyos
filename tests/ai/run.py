#!/usr/bin/env python3
"""Offline x86-64 anyOS integration test. Work on a private disk and no NIC."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
from compat.desktop import desktop, options
from compat.run import check


def image(args, work):
    build = REPO / "build"
    root = work / "root"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    for name, output in [("fixture", "aimock"), ("xstate", "ymmtest"), ("discovery", "uistall")]:
        obj = work / f"{name}.o"
        subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                        "-mno-red-zone", "-I", REPO / "include", "-c", HERE / f"{name}.c",
                        "-o", obj], check=True)
        subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary",
                        obj, "-o", root / "System/bin" / output], check=True)
    # The same code as both raw PT_LOAD segments and a flat binary.
    shutil.copyfile(build / "user-target/x86_64-anyos-user/release/ai.elf",
                    root / "System/bin/aielf")
    if args.q8:
        digest = hashlib.sha256(args.q8.read_bytes()).hexdigest()
        check(digest == "2eda49203f2f044f3dddf29a7dd7cc861ef5a0340f518a19613d73ba6d9c06b6",
              "expected ggml-org stories15M-q8_0.gguf")
        shutil.copyfile(args.q8, root / "q.gguf")
    args.image = work / "ai.img"
    with (work / "mkimage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", args.image, "--image-size", "4096", "--sysroot", root],
                       stdout=log, check=True)


def installed(args):
    """Boot the shipping image directly. Use a fresh default profile at 1024x768."""
    from PIL import Image, ImageChops

    with desktop(args) as (g, mouse):
        out = g.command("ai selftest", 35)
        check(b"ai: PASS native GGUF 24-token reference, profile, MCP stdio" in out,
              "missing installed model or failed MCP self-test")
        g.enter("ai")
        g.wait(rb"\[permdialog\] entering event loop", 15)
        time.sleep(.65)
        mouse.drag(582, 530)
        g.wait(rb"first_present tid=\d+ win=\d+ size=658x590", 15)
        time.sleep(.8)
        g.screenshot("home")
        mouse.drag(748, 338)
        time.sleep(2)
        g.screenshot("inference")
        # Compare against the empty control. The first sentence must wrap
        # before the right edge. The demo reply also has a manual newline.
        with Image.open(args.output / "guest-home.png") as home, \
                Image.open(args.output / "guest-inference.png") as after:
            diff = ImageChops.difference(home.convert("RGB"), after.convert("RGB"))
            text = diff.crop((210, 375, 815, 535))
            box = text.getbbox()
            check(box and box[2] < text.width - 4, "missing or clipped reply")
            check(box[3] - box[1] > 36, "expected three lines of reply text")
        print("PASS installed model, MCP and wrapped desktop reply")


def exercise(args):
    with desktop(args, extra_devices=("pci-testdev",)) as (g, mouse):
        out = g.command("ymmtest", 40)
        check(b"GETPID PASS" in out, "unstable thread identity")
        check(b"YMM PASS" in out or b"YMM unavailable" in out, "bad SIMD context")
        for app in ("ai", "aielf"):
            out = g.command(f"{app} selftest", 30)
            check(b"ai: PASS native GGUF 24-token reference, profile, MCP stdio" in out, app)
            check(b"PCI 1b36:0005" in out, "missing unmatched device")
        for cmd in ("ai selftest --desktop", "uistall"):
            out = g.command(cmd, 35)
            discovery = re.search(rb"desktop MCP discovery (\d+) ms unavailable=(\d+) found=true", out)
            check(discovery, "Calculator missing from global window list")
            if cmd == "uistall":
                check(int(discovery[2]) >= 12, "missing stalled test queues")
                check(int(discovery[1]) < 4000, "window discovery exhausted its budget")
            check(b"ai: PASS desktop MCP rejected stale targets" in out, "stale target accepted")
            check(b"ai: PASS desktop MCP Calculator 7 + 5 = 12" in out, "wrong Calculator result")
            check(b'"jsonrpc":' not in out, "desktop MCP traffic exposed on serial")
        for cmd, expected in [("ai bench", b"outside in the p\n"),
                              ("ai bench /q.gguf", b"outside in the sunshine. One day,\n")]:
            if "gguf" in cmd and not args.q8:
                continue
            out = g.command(cmd, 60).replace(b"\r", b"")
            check(expected in out and b"generated=24" in out, "greedy reference")
            check(b"gpu_projections=0 " in out, "VGA unexpectedly reported GPU results")
            for line in out.splitlines():
                if b"ai: " in line:
                    print(line.decode(errors="replace"))
        if args.q8:
            g.enter("ai bench --gpu /q.gguf")
            g.wait(rb"ai: GPU benchmark requires a supported device and verified large projections", 20)
            g.wait(rb"lxe exit: tid=\d+ parent=\d+ code=1 ", 10)
            print("PASS explicit GPU benchmark refuses software-only VGA")
        # This temporary user's one-time permission dialog is part of the test.
        g.enter("ai setup local codertest")
        g.wait(rb"\[permdialog\] entering event loop", 15)
        time.sleep(.65)
        mouse.drag(582, 530)
        g.wait(rb"first_present tid=\d+ win=\d+ size=448x206", 15)
        g.screenshot("offer")
        mouse.drag(743, 240)  # Später
        time.sleep(.6)
        g.enter("ai setup local codertest")
        g.wait(rb"first_present tid=\d+ win=\d+ size=448x206", 15)
        time.sleep(.5)
        mouse.drag(365, 500)
        g.enter("aimock")
        g.wait(rb"AI_FIXTURE_READY", 12)
        time.sleep(.8)
        check(b"AI_FIXTURE_REQUEST_OK" not in g.log.read_bytes(), "request before consent")
        mouse.drag(895, 239)
        g.wait(rb"AI_FIXTURE_REQUEST_OK", 12)
        g.wait(rb"/Users/root/Driver-1b36-0005-00ff00-00.txt", 12)
        g.screenshot("draft")
        mouse.drag(891, 239)
        g.wait(rb"\[permdialog\] entering event loop", 12)
        time.sleep(.6)
        mouse.drag(582, 480)
        g.wait(rb"first_present tid=\d+ win=\d+ size=700x500", 12)
        g.screenshot("review")
        log = g.log.read_bytes()
        check(log.count(b"AI_FIXTURE_REQUEST_OK") == 1, "unexpected requests")
        check(b"AI_FIXTURE_FAIL" not in log and b"DENIED:" not in log, "fixture or capabilities")
        print("PASS offline inference, ELF, MCP stdio and driver review")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/ai-guest")
    parser.add_argument("--q8", type=Path)
    parser.add_argument("--installed", action="store_true",
                        help="test the default desktop and demo model on --image directly")
    args = parser.parse_args()
    if args.installed:
        if args.q8:
            parser.error("--installed cannot inject --q8")
        installed(args)
    else:
        with tempfile.TemporaryDirectory() as work:
            image(args, Path(work))
            exercise(args)
