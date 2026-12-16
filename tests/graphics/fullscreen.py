#!/usr/bin/env python3
"""Exercise real Alt+Enter, animated pixels and context retirement under KVM.

Run from the root with an already built UEFI image. For VirGL under Mesa's
software renderer use xvfb-run -a python3 tests/graphics/fullscreen.py --virgl.
Requires Pillow. All writes go to a disposable snapshot.
"""
import argparse
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.run import Guest, check


def wait_until(read, accept, what, seconds=15):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        result = read()
        if accept(result):
            return result
        time.sleep(.15)
    raise RuntimeError(f"timeout waiting for {what}")


def verify(guest, work, cycles, virgl):
    guest.wait(rb"\[UEFI\] Framebuffer:")
    time.sleep(1)
    guest.key("v")
    guest.wait(rb"compositor: first_present tid=")
    mapping = re.findall(rb"Framebuffer mapped to compositor at .*?\(1024x768, pitch=4096, phys=(0x[0-9a-f]+)", guest.log.read_bytes())
    check(mapping, "expected 1024x768 with tightly packed BGRX")
    address = int(mapping[-1], 16)
    raw = work / "frame.raw"

    def screen():
        guest.send(f'pmemsave {address:#x} {1024 * 768 * 4} "{raw}"')
        return Image.frombytes("RGB", (1024, 768), raw.read_bytes(), "raw", "BGRX")

    def login(frame):
        return any(frame.getpixel((390, y)) == (221, 137, 53) for y in (417, 442))

    wait_until(screen, login, "desktop login", 35)
    time.sleep(.4)
    guest.key("right")
    time.sleep(.45)
    guest.key("ret")
    guest.wait(rb"authenticated as root|authentication complete, uid=0|dock: screen_size=")
    time.sleep(4)
    guest.key("alt-r")
    guest.wait(rb"580x64|spawn: ./System/Runner.app.")
    time.sleep(.8)
    guest.enter("gl demo")
    guest.wait(rb"gldemo: entering event loop", 25)
    time.sleep(.9)
    # This area lies outside the starting 520x460 canvas and inside the
    # floor of the fullscreen scene. A mere mode event or an old partial
    # frame will not pass the brightness and contrast check.
    floor = (680, 550, 995, 680)
    window = screen().crop(floor)

    def complete(frame):
        region = frame.crop(floor)
        if ImageChops.difference(window, region).getbbox() is None:
            return False
        lo, hi = region.convert("L").getextrema()
        return hi - lo > 70

    for turn in range(cycles):
        guest.key("alt-ret")
        guest.wait(rb"gldemo: fullscreen ENTER 1024x768 stride=1024 fb=0x0", 10)
        before = wait_until(screen, complete, "full-width floor")
        # Exclude FPS, cursor and toolbar. Require moving geometry in the
        # lower half of the full-size window, not just changing title text.
        area = (180, 300, 915, 582)

        def moving(frame):
            diff = ImageChops.difference(frame.crop(area), before.crop(area))
            return sum(diff.convert("L").histogram()[12:]) > 1200

        wait_until(screen, moving, "animated scene")
        guest.key("alt-ret")
        guest.wait(rb"gldemo: fullscreen EXIT", 10)
        wait_until(screen, lambda f: f.crop(floor).tobytes() == window.tobytes(), "wallpaper")
        print(f"cycle {turn + 1} fullscreen, animation and restore passed", flush=True)

    guest.key("alt-f4")
    time.sleep(2)
    if virgl:
        trace = (work / "gpu.trace").read_bytes()
        created = re.findall(rb"cmd_ctx_create ctx (0x[0-9a-f]+)", trace)
        freed = re.findall(rb"cmd_ctx_destroy ctx (0x[0-9a-f]+)", trace)
        check(len(set(created)) >= 2, "compositor and GL Demo must have distinct contexts")
        check(created[-1] in freed and created[0] not in freed, "process context not retired")
        print("VirGL context retirement passed")
    check(not re.search(rb"EXCEPTION|PANIC|SPIN TIMEOUT|SHOOTDOWN TIMEOUT|GPU draw failed",
                        guest.log.read_bytes()), "unexpected guest diagnostics")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--image", type=Path, default=Path("build/anyos-uefi.img"))
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--cycles", type=int, default=3)
    parser.add_argument("--virgl", action="store_true", help="use SDL + VirGL with Mesa llvmpipe")
    args = parser.parse_args()
    check(args.cycles > 0, "need at least one fullscreen cycle")
    with tempfile.TemporaryDirectory(prefix="fullscreen-", dir="build") as temp:
        work = Path(temp).resolve()
        monitor, log = work / "monitor", work / "guest.log"
        env = os.environ.copy()
        graphics = ["-display", "none", "-vga", "std"]
        if args.virgl:
            env.update(LIBGL_ALWAYS_SOFTWARE="1", GALLIUM_DRIVER="llvmpipe",
                       SDL_VIDEODRIVER="x11", __GLX_VENDOR_LIBRARY_NAME="mesa")
            graphics = ["-device", "virtio-vga-gl,xres=1024,yres=768", "-display", "sdl,gl=on",
                        "-trace", "enable=virtio_gpu_cmd_*", "-trace", f"file={work}/gpu.trace"]
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048M",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=disk,file={args.image},format=raw,snapshot=on",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk,bus=ahci0.0",
               "-no-reboot", "-nic", "none", "-serial", f"file:{log}",
               "-monitor", f"unix:{monitor},server=on,wait=off", *graphics]
        with subprocess.Popen(cmd, env=env) as proc, socket.socket(socket.AF_UNIX) as sock:
            try:
                wait_until(monitor.exists, bool, "QEMU monitor")
                sock.settimeout(8)
                sock.connect(str(monitor))
                verify(Guest(proc, sock, log, False), work, args.cycles, args.virgl)
            except Exception:
                print(f"last diagnostics: {log.read_bytes()[-800:]!r}" if log.exists() else "no log")
                raise
            finally:
                if proc.poll() is None:
                    try:
                        sock.sendall(b"quit\n")
                        proc.wait(3)
                    except (OSError, subprocess.TimeoutExpired):
                        proc.terminate()


if __name__ == "__main__":
    main()
