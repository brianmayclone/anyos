#!/usr/bin/env python3
"""Scroll a 92,160px mixed page under KVM, checking guest scanout for gaps."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
from statistics import median

from guest_paint import framebuffer
from compat.desktop import desktop, options
from compat.run import check


def stage(build, work, binary):
    root, image = work / "root", work / "scroll.img"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    check(not (root / "System").is_symlink(), "unexpected System link")
    if binary:
        target = root / "Applications/Surf.app/Surf"
        target.unlink()
        shutil.copyfile(binary, target)
    # A full-height colored edge distinguishes a missing tile from content,
    # including the gaps between the rounded cards. No network resources.
    html = """<!doctype html><meta charset="utf-8"><title>Scroll test</title>
    <style>
    * { margin: 0; padding: 0; }
    body { background: #10243b; color: #eef4fa; font-family: sans-serif; }
    section { height: 256px; padding-left: 52px; }
    article { height: 214px; width: 712px; border: 3px solid #6fa7c9;
              border-radius: 30px; background: linear-gradient(140deg, #1d4271, #243456); }
    h1 { padding: 36px; font-size: 32px; } p { padding-left: 36px; font-size: 18px; }
    </style>"""
    colors = ("#146181", "#076c64", "#3c487b", "#396386", "#325764")
    for n in range(360):
        html += f"""<section style="background:{colors[n % len(colors)]}">
        <article><h1>Section {n+1}</h1><p>anyOS · 92,160 px · Scroll and tile coverage</p>
        </article></section>"""
    (root / "System/scroll.html").write_text(html)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                    build / "bootx64.efi", "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", image, "--image-size", "4096", "--sysroot", root],
                   check=True, stdout=subprocess.DEVNULL)
    return image


def verify(guest, mouse):
    keys = {"/": "shift-7", ":": "shift-dot", ".": "dot", " ": "spc", "y": "z"}
    for c in "/Applications/Surf.app file:///System/scroll.html":
        guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
    guest.key("ret")
    guest.wait(rb"loaded local file: /System/scroll.html", 25)
    time.sleep(2)
    first = framebuffer(guest)
    first.save(guest.log.with_suffix(".png"))
    last, changes, blank, samples = None, [], 0, 0
    trace = ["sample,elapsed_ms,changed,red_min,red_max"]
    with mouse.at(780, 400) as (_, press):
        start = time.monotonic()
        for i in range(150):
            if i < 120:
                press("wheel-down", True)
                press("wheel-down", False)
            frame = framebuffer(guest)
            # Sample three columns in the colored band, away from cursor,
            # text, corners, shadow, browser chrome and scrollbars.
            stripe = frame.crop((78, 130, 81, 644))
            now = time.monotonic() - start
            low, high = stripe.getextrema()[0]
            if high > 225:
                blank += 1
                if blank == 1:
                    frame.save(guest.log.with_name("gap.png"))
            current = stripe.tobytes()
            trace.append(f"{i},{now * 1000:.2f},{int(current != last)},{low},{high}")
            if current != last:
                changes.append(now)
            last = current
            samples += 1
            time.sleep(max(0, start + (i + 1) / 30 - time.monotonic()))
    frame.save(guest.log.with_name("end.png"))
    guest.log.with_name("frames.csv").write_text("\n".join(trace) + "\n")
    intervals = [round(1000 * (b - a)) for a,b in zip(changes, changes[1:])]
    check(len(intervals) >= 10, f"scroll did not advance ({len(intervals)} changes)")
    print(f"{samples} samples, {len(intervals)} changed, median {median(intervals)}ms, "
          f"longest {max(intervals)}ms between changes, white gaps {blank}", flush=True)
    check(blank == 0, "missing tile during scroll")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/scroll")
    parser.add_argument("--surf", type=Path, help="alternative anyOS Surf binary for guest comparison")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        args.image = stage(Path(__file__).resolve().parents[2] / "build", Path(work), args.surf)
        with desktop(args) as pair:
            verify(*pair)
