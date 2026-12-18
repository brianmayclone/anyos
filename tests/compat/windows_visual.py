#!/usr/bin/env python3
"""Win64 control and GDI invariants on the stock 100% anyOS desktop.

Requires Pillow. The independently runnable visual.exe uses only Win32 imports.
No Windows golden images, fonts or theme-specific RGB values are assumed.
"""
import argparse
import fcntl
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from PIL import Image, ImageChops
from linux_gui import boot
from qmp_mouse import pointer
from run import check, stage_image

HERE = Path(__file__).resolve().parent


def stage(root, disk, args):
    build = args.build
    shutil.copytree(build / "sysroot", root, symlinks=True)
    subprocess.run([HERE / "build-pe-visual.sh", args.output / "visual.exe", root / "System/bin"], check=True)
    shutil.copyfile(args.output / "visual.exe", root / "System/bin/visual.exe")
    with (args.output / "stage.log").open("w") as log:
        subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                        build / "bootx64.efi", "--kernel",
                        build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                        "--output", disk, "--image-size", "2048", "--sysroot", root],
                       stdout=log, stderr=subprocess.STDOUT, check=True)


def inspect_pixels(path):
    frame = Image.open(path).convert("RGB")
    # Match the two corner markers instead of assuming desktop placement.
    marker = (23, 76, 182)
    points = [(x, y) for y in range(frame.height - 379) for x in range(frame.width - 639)
              if frame.getpixel((x, y)) == marker and frame.getpixel((x + 639, y + 379)) == marker]
    check(len(points) == 1, "could not locate unobscured client area")
    x, y = points[0]
    image = frame.crop((x, y, x + 640, y + 380))
    image.save(path.with_name("client.png"))
    normal, default, disabled, pressed = (image.getpixel((left + 10, 48))
                                           for left in (24, 176, 328, 480))
    check(normal != default and normal != pressed, "missing default or pressed push button state")

    def ink(region):
        return sum(n for n, shade in image.crop(region).convert("L").getcolors() if shade < 144)

    check(ink((46, 94, 144, 128)) > 25, "checkbox caption is unreadable")
    check(ink((176, 94, 196, 128)) > 60 and ink((260, 94, 300, 128)) == 0,
          "radio button rendered as a rectangular push button")
    check(ink((328, 94, 456, 128)) > 25, "static text is unreadable")
    check(disabled != (255, 255, 255), "disabled control disappeared")

    # Look below the glyph baseline for a contiguous, contrasting stroke
    # in the stock 13 px captions. Skip the check and radio indicators.
    for left, top, baseline in ((24, 34, 23), (176, 34, 23), (24, 94, 23),
                                (176, 94, 23), (328, 94, 14)):
        background = image.getpixel((left + 115, top + 16))
        stroke = 0
        for x in range(left + 24, left + 110):
            pixel = image.getpixel((x, top + baseline))
            contrast = max(abs(a - b) for a, b in zip(pixel, background))
            stroke = stroke + 1 if contrast > 130 else 0
            if stroke >= 7:
                break
        check(stroke >= 7, f"missing mnemonic underline at {left}, {top}")
    labels = [ImageChops.invert(image.crop((x, 69, x + 128, 93))).getbbox() for x in (24, 176)]
    check(all(labels) and labels[1][3] - labels[1][1] > labels[0][3] - labels[0][1] + 2,
          f"WM_SETFONT did not change native caption height {labels}")
    print("Win64 label ink bounds at 11 and 18 px", labels)
    heights = []
    for top in (168, 244):
        left, right = (image.crop((x, top, x + 212, top + 48)) for x in (24, 252))
        check(not ImageChops.difference(left, right).getbbox(), "DrawTextW and TextOutW differ")
        bounds = ImageChops.invert(left).getbbox()
        check(bounds and bounds[2] > 45, "empty text or missing glyphs")
        heights.append(bounds[3] - bounds[1])
        check(ink((480, top, 552, top + 48)) > 45 and ink((552, top, 622, top + 48)) == 0,
              "text missing or extending beyond its clipping rectangle")
    check(heights[1] > heights[0], "selected larger font did not increase rendered height")


def verify(guest):
    guest.command("wxe setup")
    guest.enter("wxe run /system/bin/visual.exe")
    out = guest.wait(rb"VISUAL(?: [0-9]+){16} READY|wxe run: process", 60)
    match = re.search(rb"VISUAL((?: [0-9]+){16}) READY", out)
    check(match, "visual application failed before reporting metrics")
    guest.screenshot("sample")
    for key in ("alt-d", "alt-l"):
        guest.key(key)
    for key, event in (("s", "S"), ("g", "G"), ("a", "A"), ("e", "E"), ("s", "X")):
        guest.key("alt-" + key)
        marker = ("ACCESS " + event).encode()
        response = guest.wait(rb"ACCESS [A-Z]|wxe run: process", 20)
        check(marker in response, "missing or incorrect access key " + event)
    result = guest.wait(guest.done, 60)
    check(re.search(rb"wxe run: process [0-9]+ exited with 0\b", result), "probe did not exit normally")
    values = list(map(int, match[1].split()))
    print("Win64 DPI, button states and text measurements", values)
    check(values[:3] == [96, 96, 1] and values[3] & 4, "DPI, checkbox or pushed state incorrect")
    for start in (4, 10):
        height, narrow, wide, extent, box_width, box_height = values[start:start + 6]
        check(height > 0 and 0 < narrow < wide == box_width and extent == box_height,
              "proportional text extents disagree with DrawTextW")
    check(values[10] > values[4] and values[12] > values[6], "font size ignored by metrics")
    inspect_pixels(guest.log.with_name("verify-sample.png"))
    print("PASS Win64 control and text pixels, Alt access keys and focus")


def owner_draw(guest, qmp):
    for abi in ("x86", "x64"):
        name = "owner" + abi
        guest.enter(f"wxe run /system/bin/{name}.exe")
        output = guest.wait(rb"DRAW READY|wxe run: process", 45)
        check(b"DRAW READY" in output, f"{abi} metrics or owner-draw callback failed")
        with pointer(guest, qmp) as mouse:
            mouse((0, 0))
        guest.screenshot(name)
        image = Image.open(guest.log.with_name(f"verify-{name}.png")).convert("RGB")
        # DT_NOCLIP anchored at (24, 8) with an empty height. Both words
        # must render, one line each, above the large owner-drawn button.
        for top in (118, 137):
            line = image.crop((144, top, 240, top + 19)).convert("L")
            check(sum(n for n, shade in line.getcolors() if shade < 144) > 25,
                  f"{abi} zero-height DT_NOCLIP text is missing at {top}")
        # A one-pixel black pen bounds both solid interiors. The large button
        # crosses a transport boundary. Require a contiguous final image.
        for color, w, h in (((252, 184, 64), 14, 14), ((161, 51, 130), 278, 70)):
            xy = next(((x, y) for y in range(image.height) for x in range(image.width)
                       if image.getpixel((x, y)) == color), None)
            check(xy, f"missing {abi} owner-drawn button")
            x, y = xy
            check(image.crop((x, y, x + w, y + h)).getcolors() == [(w * h, color)],
                  f"{abi} button bitmap clipped or overwritten")
        with pointer(guest, qmp) as mouse:
            mouse((x + 30, y + 24), "down", "up")
            mouse((0, 0))
        for phase in ("HIDDEN", "RESTORED"):
            event = f"DRAW {phase}".encode()
            check(event in guest.wait(event + rb"|wxe run: process", 20), f"{abi} {phase} transition failed")
            tag = f"{name}-{phase.lower()}"
            guest.screenshot(tag)
            shot = Image.open(guest.log.with_name(f"verify-{tag}.png")).convert("RGB")
            check((shot.getpixel((146, 176)) == color) == (phase == "RESTORED"),
                  f"{abi} {phase} visibility mismatch")
            if phase == "RESTORED":
                check(shot.crop((115, 145, 393, 215)).getcolors() == [(278 * 70, color)],
                      f"{abi} did not restore the window at the requested position")
        result = guest.wait(guest.done, 30)
        check(re.search(rb"wxe run: process [0-9]+ exited with 0\b", result),
              f"{abi} native button activation failed")
        print(f"PASS {abi} metrics before layout, owner drawing, resize and native click")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--host-gpu", help="optional shared GPU adapter")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        with (args.build / ".guest-verify.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            disk = stage_image(Path(work), stage, args)
        with tempfile.TemporaryDirectory() as sockets:
            qmp = str(Path(sockets) / "qmp")
            with boot(args, disk, fresh=True, qmp=qmp) as guest:
                verify(guest)
                owner_draw(guest, qmp)


if __name__ == "__main__":
    main()
