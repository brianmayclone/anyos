#!/usr/bin/env python3
"""Check native ARM64 MXE in the stock desktop. See docs/arm64/mxe.md."""
import argparse
from pathlib import Path
import re
import shutil
import sys
import tempfile
import time

# Share the offline ARM64 snapshot, sign-in and Terminal automation.
sys.path.insert(0, str(Path(__file__).resolve().parent / "wxe-arm64"))
import image


def orbit_pixels(frame):
    """Locate the window by its moon, then check the projected planet and rings."""
    header, _, pixels = frame.partition(b"\n255\n")
    magic, width, height = header.split()
    width, height = int(width), int(height)
    if magic != b"P6" or len(pixels) != 3 * width * height:
        raise RuntimeError("invalid QEMU framebuffer")
    moon = bytes.fromhex("ecf5ff")
    # The first full 40-pixel chord is four rows above the moon's centre.
    start = pixels.find(moon * 40)
    row, col = divmod(start // 3, width)
    left, top = col - 56, row - 52
    if start < 0 or start % 3 or not (0 <= left <= width - 480 and 0 <= top <= height - 300):
        raise RuntimeError("missing CAMetalLayer moon")
    # Compare the flat colour regions in screen coordinates. Ignore the sky,
    # where stars and a gradient are rounded by the shader.
    checked = wrong = 0
    for y in range(300):
        for x in range(480):
            u, v = x + .5 - 240, y + .5 - 150
            planet = u*u + v*v < 95**2
            h = v + .22*u
            radius = u*u + 16*h*h
            ring = (145**2 < radius < 182**2 or 193**2 < radius < 196**2) and (not planet or h > 0)
            i = 3 * (width * (top + y) + left + x)
            rgb = int.from_bytes(pixels[i:i+3], "big")
            if ring:
                expected = 0x33dccc if radius < 175**2 else 0xacfcee if radius < 182**2 else 0x6189d5
            elif planet:
                if (u + 33)**2 + (v + 19)**2 > 102**2:
                    expected = 0x83346d
                elif h < -32:
                    expected = 0xffce75
                elif h <= 14:
                    expected = 0xff9b53
                else:
                    expected = 0xf15955 if h <= 66 else 0xb93760
            elif (u + 164)**2 + (v + 94)**2 < 20**2:
                expected = 0xecf5ff
            else:
                continue
            checked += 1
            wrong += rgb != expected
    # Allow a few subpixel differences at the contours across LLVM versions.
    if wrong > checked // 1000:
        raise RuntimeError(f"CAMetalLayer mismatch at {wrong} of {checked} foreground pixels")
    print(f"PASS CAMetalLayer at ({left}, {top}), {checked - wrong}/{checked} pixels", flush=True)


def metal_window(guest, screenshot):
    guest.enter("mxe run /System/mxe/tests/metal-layer-arm64")
    out = guest.wait(rb"MXE CAMetalLayer ready 480x300", 150)
    # AppKit presents asynchronously after the command buffer has completed.
    time.sleep(2)
    frame = guest.log.parent / "orbit.ppm"
    guest.send(f'screendump "{frame}"')
    if screenshot:
        guest.send(f'screendump "{screenshot.resolve()}" -f png')
        if not screenshot.is_file():
            raise RuntimeError("missing Metal screenshot")
    orbit_pixels(frame.read_bytes())
    out += guest.wait(rb"MXE CAMetalLayer closed", 40)
    out += guest.wait(guest.done, 30)
    owner = re.search(rb"spawn: '/System/bin/mxe' -> T(\d+) ", out)
    if not owner or b"spawn: '/System/mxe/bin/mxe-host'" not in out or not re.search(
            rb"first_present tid=" + owner[1] + rb" win=\d+ size=480x300\b", out):
        raise RuntimeError("missing Metal window presentation by the MXE process")


def exercise(guest, full, metal, window, screenshot):
    image.sign_in(guest)
    out = guest.command("mxe-check", 120, expected_status=42)
    if out.count(b"spawn: '/System/mxe/bin/mxe-host'") != 6:
        raise RuntimeError("expected six native Mach-O launches")
    print("PASS six native Mach-O cases", flush=True)
    if window:
        metal_window(guest, screenshot)
    if metal:
        for arguments, success in (("pipelines 2", rb"pipelines: 2 of 2 threads right, 0 failures"),
                                   ("metal /System/mxe/tests/demo.metallib", rb"[1-9]\d* checks, 0 failures")):
            out = guest.command(f"mxe run /System/mxe/tests/{arguments}", 360, expected_status=0)
            if b"spawn: '/System/mxe/bin/mxe-host'" not in out or not re.search(success, out):
                raise RuntimeError(f"missing Metal result for {arguments}")
            print(f"PASS {arguments} via mxe run", flush=True)
    if not full:
        return
    for name in ("pages", "foundation", "appkit"):
        # The CLI supplies the desktop connection. Launching the host directly
        # would let AppKit pass its own window checks without a visible window.
        out = guest.command(f"mxe run /System/mxe/tests/{name}-arm64", 180)
        if b"spawn: '/System/mxe/bin/mxe-host'" not in out:
            raise RuntimeError(f"missing native MXE host for {name}")
        if name == "appkit":
            owner = re.search(rb"spawn: '/System/bin/mxe' -> T(\d+) ", out)
            if not owner or not re.search(rb"first_present tid=" + owner[1] + rb" win=\d+ size=320x100\b", out):
                raise RuntimeError("no AppKit window presented by this MXE process")
        print(f"PASS {name} via mxe run", flush=True)


def main():
    build = Path("build/arm64")
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--kernel", type=Path, default=build / "kernel.elf")
    cli.add_argument("--image", type=Path, default=build / "anyos-mxe.img")
    cli.add_argument("--log", type=Path, help="retain the guest serial log")
    cli.add_argument("--full", action="store_true", help="also check memory pages, Foundation and AppKit")
    cli.add_argument("--metal", action="store_true", help="run both Mach-O Metal tests on a prepared disk")
    cli.add_argument("--metal-window", action="store_true", help="check the CAMetalLayer image on the desktop")
    cli.add_argument("--screenshot", type=Path, help="save a PNG of the Metal window")
    args = cli.parse_args()
    if args.screenshot and not args.metal_window:
        cli.error("--screenshot requires --metal-window")
    with tempfile.TemporaryDirectory(prefix="native-mxe-") as tmp:
        work = Path(tmp)
        (work / "test.img").symlink_to(args.image.resolve(strict=True))
        try:
            # LSE and LRCPC are both required by native Mach-O programs.
            image.check(work, args.kernel, lambda guest: exercise(guest, args.full, args.metal, args.metal_window, args.screenshot), cpu="max", memory="2G")
        finally:
            if args.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", args.log)


if __name__ == "__main__":
    main()
