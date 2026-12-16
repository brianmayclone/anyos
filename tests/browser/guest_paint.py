#!/usr/bin/env python3
"""Check Surf layout and gradient pixels exclusively inside an anyOS KVM guest.

Run from the root after building the UEFI image. Use xvfb-run -a with --virgl
to exercise VirGL over Mesa llvmpipe. No network or host browser is needed.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import socket
from statistics import median
import subprocess
import sys
import tempfile
import time

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from compat.run import Guest, check
from graphics.fullscreen import wait_until


def stage(build, dest, image):
    root = dest / "sysroot"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    check(not (root / "System").is_symlink(), "unexpected System link")
    for source, name in [(HERE / "selector-lists.html", "selectors.html"),
                         (HERE.parent / "graphics/linear.html", "linear.html"),
                         (HERE / "numeric.html", "numeric.html"),
                         (HERE / "script_timer_handoff.html", "handoff.html")]:
        target = root / "System" / name
        target.unlink(missing_ok=True)
        shutil.copyfile(source, target)
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                    build / "bootx64.efi", "--kernel",
                    build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", image, "--image-size", "4096", "--sysroot", root],
                   check=True, stdout=subprocess.DEVNULL)


def framebuffer(guest):
    # Read the scanout buffer in both modes. HMP screendump can fail for GL.
    mapping = re.findall(rb"Framebuffer mapped to compositor at .*?\(1024x768, pitch=4096, phys=(0x[0-9a-f]+)", guest.log.read_bytes())
    check(mapping, "expected 1024x768 tightly packed framebuffer")
    path = guest.log.with_suffix(".raw")
    guest.send(f'pmemsave {int(mapping[-1], 16):#x} {1024 * 768 * 4} "{path}"')
    return Image.frombytes("RGB", (1024, 768), path.read_bytes(), "raw", "BGRX")


def launch_terminal(guest):
    # Both the login screen and the final pixels come from guest memory.
    # A GL scanout can leave QEMU's ordinary screendump frozen at boot.
    guest.wait(rb"\[UEFI\] Framebuffer:")
    time.sleep(1)
    guest.key("v")
    guest.wait(rb"compositor: first_present tid=")
    wait_until(lambda: framebuffer(guest),
               lambda im: any(im.getpixel((390, y)) == (221, 137, 53) for y in (417, 442)),
               "login", 40)
    time.sleep(.6)
    guest.key("right")
    time.sleep(.5)
    guest.key("ret")
    guest.wait(rb"authenticated as root|authentication complete, uid=0|dock: screen_size=")
    time.sleep(4)
    guest.key("alt-r")
    guest.wait(rb"580x64|spawn: ./System/Runner.app.")
    time.sleep(.8)
    guest.enter("terminal")
    guest.wait(rb"win=\d+ size=640x400", 20)
    time.sleep(1)


def verify(guest, name, virgl):
    launch_terminal(guest)
    keys = {" ": "spc", ".": "dot", "/": "shift-7", ":": "shift-dot", "y": "z"}
    for c in "/Applications/Surf.app file:///System/" + name + ".html":
        guest.key(keys.get(c, "shift-" + c.lower() if c.isupper() else c))
    guest.key("ret")
    # Each boot loads exactly one local document. VirGL can print a resize
    # between the prefix and path on COM1. Check both without requiring
    # adjacent writes, then verify the page-specific results below.
    guest.wait(rb"loaded local file: ", 40)
    guest.wait(rb"/System/" + name.encode() + rb"\.html", 5)
    if name == "handoff":
        guest.wait(rb"\[surf-js\] HANDOFF_WAKE_OK", 12)
    if name == "numeric":
        guest.wait(rb"\[surf-js\] NUMERIC_(OK|ERROR)", 25)
    time.sleep(.8)
    serial = guest.log.read_bytes()
    check(not re.search(rb"EXCEPTION:|PANIC|SPIN TIMEOUT|HEAP_LOCK TIMEOUT", serial),
          "unexpected guest diagnostics")
    frame = framebuffer(guest)
    frame.save(guest.log.with_suffix(".png"))
    if name == "handoff":
        for tag in (b"HANDOFF_OK", b"HANDOFF_TICKS_OK", b"HANDOFF_WAKE_OK"):
            check(serial.count(b"[surf-js] " + tag) == 1, f"bad handoff marker {tag!r}")
        check(b"HANDOFF_ORDER_ERROR" not in serial and b"HANDOFF_CANCEL_ERROR" not in serial,
              "callback order or cancellation failed")
        # Include the 800ms worker-idle pause. A second 250ms clamp in
        # the VM previously stretched this sequence to more than 3.3s.
        times = re.findall(rb"\[surf \+(\d+)ms @\d+ms\] \[surf-js\] HANDOFF_(?:TICKS|WAKE)_OK", serial)
        check(len(times) == 2, "missing handoff timestamps")
        elapsed = int(times[1]) - int(times[0])
        check(700 <= elapsed < 2200, f"unexpected timer sequence duration {elapsed}ms")
        print(f"PASS 12 scripts, 60 callbacks, idle restart and animation frame in {elapsed}ms")
        return
    if name == "numeric":
        samples = re.findall(rb"\[surf-js\] NUMERIC_OK ([0-9,]+)", serial)
        check(len(samples) == 1, "incorrect numeric results or missing callback")
        timings = [int(value) for value in samples[0].split(b",")]
        check(len(timings) == 7, f"unexpected frame count {timings}")
        row = [x for x in range(62, 962) if frame.getpixel((x, 164)) == (24, 207, 148)]
        check(row == list(range(62, 762)), f"progress bar width {len(row)} instead of 700")
        print(f"PASS 7 frames, 1050000 calls, median per sample {median(timings)}ms, times {timings}")
        return
    # Default Surf window is centered and has a 900px content area.
    if name == "selectors":
        for y in [245, 289]:
            row = [x for x in range(62, 962) if frame.getpixel((x, y)) == (16, 106, 200)]
            check(row == list(range(62, 242)), f"unexpected selector width at {y}: {len(row)}")
        print("PASS both selector lists 180px")
        return
    if virgl:
        samples = re.findall(rb"\[webview/gpu\] linear .*?mismatch=(\d+)", serial)
        check(len(samples) >= 3 and all(int(v) == 0 for v in samples),
              f"expected three matching GPU samples, got {samples}")
        print("PASS VirGL linear gradient calibration")
    # 135 degrees in a 760x660 CSS box. Each 256-row tile must continue
    # the projection of the original full rectangle at its pixel centers.
    for y in range(528):
        for x in (4, 120, 378, 630, 754):
            r, g, b = frame.getpixel((62 + x, 124 + y))
            expected = (x + y + 1) * 255 / (760 + 660)
            check(abs(b - expected) <= 2 and r + b == 255 and g == 0,
                  f"bad projection at ({x}, {y}): {(r, g, b)}")
    print("PASS projected colors across three tiles")


def run(args, work, image, name):
    sock_path, log = work / "monitor", work / (name + ".log")
    sock_path.unlink(missing_ok=True)
    env = os.environ.copy()
    graphics = ["-display", "none", "-vga", "std"]
    if args.virgl:
        env.update(LIBGL_ALWAYS_SOFTWARE="1", GALLIUM_DRIVER="llvmpipe",
                   SDL_VIDEODRIVER="x11", __GLX_VENDOR_LIBRARY_NAME="mesa")
        graphics = ["-device", "virtio-vga-gl,xres=1024,yres=768", "-display", "sdl,gl=on"]
    cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048M",
           "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
           "-drive", f"if=none,id=disk,file={image},format=raw,snapshot=on",
           "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk,bus=ahci0.0",
           "-no-reboot", "-nic", "none", "-serial", f"file:{log}",
           "-monitor", f"unix:{sock_path},server=on,wait=off", *graphics]
    with subprocess.Popen(cmd, env=env) as proc, socket.socket(socket.AF_UNIX) as sock:
        try:
            wait_until(sock_path.exists, bool, "QEMU monitor")
            sock.settimeout(8)
            sock.connect(str(sock_path))
            verify(Guest(proc, sock, log, False), name, args.virgl)
        finally:
            if proc.poll() is None:
                try:
                    sock.sendall(b"quit\n")
                    proc.wait(4)
                except (OSError, subprocess.TimeoutExpired):
                    proc.terminate()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=HERE.parents[1] / "build")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--virgl", action="store_true")
    parser.add_argument("--case", action="append", choices=("handoff", "selectors", "linear", "numeric"))
    args = parser.parse_args()
    work = Path(tempfile.mkdtemp(prefix="surf-paint-", dir=args.build)).resolve()
    print(work, flush=True)
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        image = Path(tmp) / "test.img"
        stage(args.build, Path(tmp), image)
        for name in args.case or ("handoff", "selectors", "linear", "numeric"):
            run(args, work, image, name)


if __name__ == "__main__":
    main()
