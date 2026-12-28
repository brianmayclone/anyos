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


def moving_orbit(frame, width):
    """Measure two moving and fixed silhouettes, independent of the window position."""
    header, _, pixels = frame.partition(b"\n255\n")
    magic, w, h = header.split()
    w, h = int(w), int(h)
    if magic != b"P6" or len(pixels) != 3 * w * h:
        raise RuntimeError("invalid QEMU framebuffer")

    def extent(rgb):
        indices = [m.start() // 3 for m in re.finditer(bytes.fromhex(rgb), pixels) if m.start() % 3 == 0]
        if not indices:
            raise RuntimeError(f"missing orbit colour {rgb}")
        xs = [i % w for i in indices]
        ys = [i // w for i in indices]
        return min(xs), max(xs) - min(xs) + 1, max(ys) - min(ys) + 1

    left, span, height = extent("33dccc")
    moon, diameter, _ = extent("ecf5ff")
    # The projected ellipse has a 1:4 aspect ratio and a shear of .22.
    scale = width / 480
    if (abs(span - 350*scale) > 1 or abs(height - 350*scale*(.25**2 + .22**2)**.5) > 1
            or abs(diameter - 40*scale) > 1):
        raise RuntimeError(f"incorrect drawable at width {width}: ring {span}x{height}, moon {diameter}")
    return moon - left


def metal_motion(guest, mode="animate"):
    guest.enter(f"mxe run /System/mxe/tests/metal-layer-arm64 {mode}")
    guest.wait(rb"MXE CAMetalLayer ready 480x300", 150)
    for width, height, direction in ((480, 300, 1), (384, 240, -1)):
        size = f"{width}x{height}"
        guest.wait(b"MXE orbit drawing " + size.encode(), 90)
        positions = []
        for i in range(2):
            time.sleep(.22)
            frame = guest.log.parent / f"orbit-{size}-{i}.ppm"
            guest.send(f'screendump "{frame}"')
            positions.append(moving_orbit(frame.read_bytes(), width))
        if (positions[1] - positions[0]) * direction <= 0:
            raise RuntimeError(f"moon did not move as expected at {size}: {positions}")
        pattern = rb"MXE orbit " + size.encode() + rb" frames=(\d+) elapsed_us=(\d+)\r?\n"
        report = guest.wait(pattern, 120)
        frames, micros = map(int, re.search(pattern, report).groups())
        if frames != 48 or not micros:
            raise RuntimeError(f"invalid CADisplayLink timing at {size}")
        fps = (frames - 1) * 1_000_000 / micros
        if mode != "animate":
            stages = re.search(rb"MXE stages " + size.encode() +
                               rb" draw_us=(\d+) readback_us=(\d+) display_us=(\d+)", report)
            if not stages:
                raise RuntimeError(f"missing stage timings at {size}")
            draw, copy, display = (int(t) / (frames - 1) / 1000 for t in stages.groups())
            print(f"{mode} {size} ms/frame draw={draw:.2f} readback={copy:.2f} display={display:.2f}", flush=True)
            if mode == "cached" and b"MXE orbit reference " + size.encode() + b" matched" not in report:
                raise RuntimeError(f"missing full-frame comparison at {size}")
        print(f"PASS CADisplayLink {mode} {size} {frames} frames, {fps:.2f} FPS, moon x={positions}", flush=True)
    guest.wait(rb"MXE CAMetalLayer closed", 40)
    guest.wait(guest.done, 30)


def metal_events(guest):
    out = guest.command("mxe run /System/mxe/tests/metal-events-arm64", 150)
    for name in (b"heap placement offsets", b"automatic heap reuses", b"MTLHeap", b"MTLEvent",
                 b"MTLSharedEvent", b"reciprocal events between encoders"):
        if b"PASS " + name not in out:
            raise RuntimeError(f"missing {name.decode()} result")
    print("PASS MTLHeap placement, aliasing, MTLEvent, MTLSharedEvent and reciprocal encoder events", flush=True)


def exercise(guest, args):
    image.sign_in(guest)
    out = guest.command("mxe-check", 120, expected_status=42)
    if out.count(b"spawn: '/System/mxe/bin/mxe-host'") != 6:
        raise RuntimeError("expected six native Mach-O launches")
    print("PASS six native Mach-O cases", flush=True)
    if args.metal_window:
        metal_window(guest, args.screenshot)
    if args.metal_motion:
        metal_motion(guest)
    if args.metal_profile:
        for mode in ("profile", "cached"):
            metal_motion(guest, mode)
    if args.metal_features:
        out = guest.command("mxe run /System/mxe/tests/metal-features-arm64", 150)
        for name in (b"MTLIndirectCommandBuffer", b"MTLArgumentEncoder", b"PASS indirect dispatch",
                     b"PASS argument encoders", b"PASS compute ICB groups", b"PASS render ICB",
                     b"PASS compute ICB replay across a CPU event",
                     b"PASS GPU-generated indirect draws", b"PASS GPU-generated indirect dispatch",
                     b"PASS texture and sampler tables", b"PASS mixed and nested arguments",
                     b"PASS three-level arguments", b"PASS texture arrays", b"PASS nested sampler",
                     b"PASS heap argument tables", b"PASS threadgroup memory and atomics",
                     b"PASS fenced compute chain"):
            match = re.search(name + rb"[^\r\n]+", out)
            if not match:
                raise RuntimeError(f"missing Metal feature probe {name.decode()}")
            print(match[0].decode(), flush=True)
    if args.metal_formats:
        out = guest.command("mxe run /System/mxe/tests/metal-formats-arm64", 180, expected_status=0)
        for marker in (b"PASS compute RGBA16Float", b"PASS compute RGBA32Float",
                       b"PASS compute BGR10A2Unorm", b"PASS compute BGR10A2View",
                       b"PASS placement alias RGBA16Float", b"PASS placement alias RGBA32Float",
                       b"PASS 3D placement reuse RGBA16Float", b"PASS 3D placement reuse RGBA32Float",
                       b"PASS 3D automatic reuse RGBA16Float", b"PASS 3D automatic reuse RGBA32Float",
                       b"PASS 3D placement bounds format=115", b"PASS 3D placement bounds format=125",
                       b"PASS 3D placement RGBA16Float 4x4x4", b"PASS 3D placement RGBA32Float 4x4x4",
                       b"PASS 3D placement RGBA16Float 5x4x3", b"PASS 3D placement RGBA32Float 5x4x3",
                       b"PASS 3D LUT RGBA16Float", b"PASS 3D LUT RGBA32Float",
                       b"PASS odd 3D mips RGBA16Float", b"PASS odd 3D mips RGBA32Float",
                       b"PASS partial 3D blits RGBA16Float", b"PASS partial 3D blits RGBA32Float",
                       b"PASS 3D mip views RGBA16Float", b"PASS 3D mip views RGBA32Float",
                       b"PASS 2D array mip views", b"PASS cube mip views",
                       b"PASS cube orientation",
                       b"PASS MRT 1x", b"PASS MRT 4x",
                       b"BGRA10_XR format 552 available="):
            match = re.search(marker + rb"[^\r\n]+", out)
            if not match:
                raise RuntimeError(f"missing Metal format probe {marker.decode()}")
            print(match[0].decode(), flush=True)
    if args.metal_events:
        metal_events(guest)
    if args.metal:
        for arguments, success in (("pipelines 2", rb"pipelines: 2 of 2 threads right, 0 failures"),
                                   ("metal /System/mxe/tests/demo.metallib", rb"[1-9]\d* checks, 0 failures")):
            out = guest.command(f"mxe run /System/mxe/tests/{arguments}", 360, expected_status=0)
            if b"spawn: '/System/mxe/bin/mxe-host'" not in out or not re.search(success, out):
                raise RuntimeError(f"missing Metal result for {arguments}")
            print(f"PASS {arguments} via mxe run", flush=True)
    if not args.full:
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
    cli.add_argument("--metal-motion", action="store_true", help="time CADisplayLink across a window resize")
    cli.add_argument("--metal-profile", action="store_true", help="compare full and cached Orbit drawing")
    cli.add_argument("--metal-formats", action="store_true", help="verify compute texture formats, MRT and MSAA resolve")
    cli.add_argument("--metal-features", action="store_true", help="verify compute ICBs, indirect dispatch and argument encoders")
    cli.add_argument("--metal-events", action="store_true", help="test heap allocations and Metal event ordering")
    cli.add_argument("--screenshot", type=Path, help="save a PNG of the Metal window")
    args = cli.parse_args()
    if args.screenshot and not args.metal_window:
        cli.error("--screenshot requires --metal-window")
    with tempfile.TemporaryDirectory(prefix="native-mxe-") as tmp:
        work = Path(tmp)
        (work / "test.img").symlink_to(args.image.resolve(strict=True))
        try:
            # LSE and LRCPC are both required by native Mach-O programs.
            image.check(work, args.kernel, lambda guest: exercise(guest, args), cpu="max", memory="2G")
        finally:
            if args.log and (work / "serial").exists():
                shutil.copyfile(work / "serial", args.log)


if __name__ == "__main__":
    main()
