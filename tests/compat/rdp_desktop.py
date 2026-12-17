#!/usr/bin/env python3
"""Exercise the actual anyOS RDP server on a disposable offline test disk."""
from contextlib import contextmanager
import ctypes as c
import os
from pathlib import Path
import re
import secrets
import statistics
import subprocess
import tempfile
import time

from PIL import ImageGrab
from linux_gui import HERE, boot, check, parser


def stage(args, temp, password):
    project = HERE / "rdp_fixture"
    build = args.build.resolve()
    target = build / "rdp-fixture"
    system = temp / "patch/System"
    (system / "bin").mkdir(parents=True)
    disk = temp / "fixture.img"
    with (args.output / "stage.log").open("w") as log:
        def run(*cmd):
            subprocess.run(cmd, check=True, stdout=log, stderr=subprocess.STDOUT)
        run("cargo", "build", "--release", "--locked", "--manifest-path", project / "Cargo.toml",
            "--target", HERE.parents[1] / "x86_64-anyos-user.json", "--target-dir", target,
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem")
        run(build / "buildsystem/anyelf", "bin", target / "x86_64-anyos-user/release/rdptest.elf",
            system / "bin/rdptest")
        # Nothing in the source image is modified. The test binary and
        # random password only exist together on this private copy.
        run("cp", "--sparse=always", args.image.resolve(), disk)
        (system / "testpw").write_bytes(password)
        run(build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
            "--kernel", args.kernel or build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output", disk, "--image-size", "4096", "--sysroot", system.parent)
    return disk


@contextmanager
def client(args, pin, password):
    cmd = [args.client, f"/v:127.0.0.1:{args.port}", "/sec:tls", "/u:root", "/from-stdin:force",
           "/cert:fingerprint:sha256:" + pin, "/size:1024x768", "/bpp:32", "-decorations",
           "-clipboard", "/audio-mode:2"]
    if args.avc:
        cmd.append("/gfx:AVC420")
    with (args.output / "client.log").open("wb") as log:
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=log, stderr=log)
        try:
            proc.stdin.write(password + b"\n")
            proc.stdin.close()
            yield proc
        finally:
            proc.terminate()
            proc.wait(timeout=8)


def capture(path):
    frame = ImageGrab.grab(xdisplay=os.environ["DISPLAY"]).convert("RGB")
    frame.save(path)
    return frame


def measure(args):
    # The test login leaves a 640x400 Terminal window centered on the
    # 1024x768 desktop. Locate its last green /> prompt, then time each
    # normal key press until its glyph replaces the solid or blank cursor.
    x = c.CDLL("libX11.so.6")
    xt = c.CDLL("libXtst.so.6")
    x.XOpenDisplay.restype = x.XGetImage.restype = c.c_void_p
    x.XDefaultRootWindow.restype = c.c_ulong
    d = c.c_void_p(x.XOpenDisplay(os.environ["DISPLAY"].encode()))
    check(bool(d), "Xvfb connection failed")
    win = c.c_ulong(x.XDefaultRootWindow(d))

    def key(code):
        xt.XTestFakeKeyEvent(d, code, 1, 0)
        xt.XTestFakeKeyEvent(d, code, 0, 0)
        x.XFlush(d)

    def glyph(left, top):
        image = c.c_void_p(x.XGetImage(d, win, left, top, 8, 14, c.c_ulong(-1), 2))
        check(bool(image), "X11 readback failed")
        try:
            return sum((x.XGetPixel(image, u, v) & 255) > 110 for u in range(8) for v in range(14))
        finally:
            x.XDestroyImage(image)

    try:
        xt.XTestFakeMotionEvent(d, 0, 390, 400, 0)
        xt.XTestFakeButtonEvent(d, 1, 1, 0)
        xt.XTestFakeButtonEvent(d, 1, 0, 0)
        x.XFlush(d)
        time.sleep(.3)
        frame = capture(args.output / "desktop.png")
        check(frame.size == (1024, 768), "run under Xvfb with -screen 0 1024x768x24")
        rows = [y for y in range(265, 601) if any(
            g > 120 and g > r + 38 and g > b + 38
            for r, g, b in (frame.getpixel((col, y)) for col in range(196, 212)))]
        check(rows, "missing Terminal prompt")
        top = 242 + round((max(rows) - 242 - 10) / 14) * 14
        times = []
        for i in range(40):
            left = 220 + i * 8
            start = time.perf_counter_ns()
            key(38)  # a
            while not 6 < glyph(left, top) < 85:
                check(time.perf_counter_ns() - start < 2_000_000_000, f"missing glyph {i}")
                time.sleep(.001)
            times.append((time.perf_counter_ns() - start) / 1e6)
            # Vary spacing to sample different phases of the render loop.
            time.sleep(.055 + ((i * 17) % 46) / 1000)
        capture(args.output / "typing.png")
        print("key-to-pixel ms", " ".join(f"{n:.2f}" for n in times))
        print(f"PASS n={len(times)} median={statistics.median(times):.2f} ms "
              f"p95={sorted(times)[37]:.2f} ms", flush=True)
        for _ in times:
            key(22)  # Backspace
            time.sleep(.035)
        time.sleep(.5)
    finally:
        x.XCloseDisplay(d)


def disable_from_client(frame):
    # The guest fixture launches Settings --rdp. Exercise mouse control
    # and revocation through the same encrypted channel under test.
    def green(pixel):
        r, g, b = pixel
        return g > 120 and g > r + 55 and g > b + 40

    check(green(frame.getpixel((904, 190))), "RDP settings did not open with access enabled")
    # Apply follows the account list. Its vertical position depends on
    # the number of local users. Find its two unobstructed side margins.
    rows = [y for y in range(430, 660)
            if all(all(value > frame.getpixel((804, y))[0] + 20 for value in frame.getpixel((col, y)))
                   for col in (841, 940))]
    check(len(rows) >= 20, "missing Apply button")
    x = c.CDLL("libX11.so.6")
    xt = c.CDLL("libXtst.so.6")
    x.XOpenDisplay.restype = c.c_void_p
    d = c.c_void_p(x.XOpenDisplay(os.environ["DISPLAY"].encode()))
    check(bool(d), "Xvfb connection failed")
    try:
        for xx, yy in [(910, 190), (890, rows[len(rows) // 2])]:
            xt.XTestFakeMotionEvent(d, 0, xx, yy, 0)
            x.XFlush(d)
            time.sleep(.15)
            xt.XTestFakeButtonEvent(d, 1, 1, 0)
            xt.XTestFakeButtonEvent(d, 1, 0, 0)
            x.XFlush(d)
            time.sleep(.4)
    finally:
        x.XCloseDisplay(d)


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--port", type=int, default=23389)
    cli.add_argument("--client", default="xfreerdp")
    cli.add_argument("--avc", action="store_true")
    args = cli.parse_args()
    check(args.image is not None, "pass --image pointing at a 4096 MiB anyOS test image")
    check("xvfb-run" in os.environ.get("XAUTHORITY", ""), "use xvfb-run -a")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    password = secrets.token_hex(16).encode()
    with tempfile.TemporaryDirectory() as scratch:
        disk = stage(args, Path(scratch), password)
        with boot(args, disk, rdp_port=args.port) as guest:
            def fixture(action):
                output = guest.command("rdptest " + action, 30)
                check(b"rdptest: OK" in output, f"{action} failed")
                return output
            check(b"rdpd: disabled" in guest.log.read_bytes(), "expected RDP off at boot")
            fixture("password")
            fixture("avc" if args.avc else "enable")
            time.sleep(.8)
            match = re.search(rb"rdptest: fingerprint ([a-f0-9]{64})", fixture("pin"))
            check(match, "missing listener certificate fingerprint")
            with client(args, match[1].decode(), password) as proc:
                guest.wait(rb"rdpd: active 1024x768", 15)
                if args.avc:
                    guest.wait(rb"rdpd: graphics AVC420", 15)
                time.sleep(2)
                check(proc.poll() is None, "client disconnected")
                measure(args)
                fixture("settings")
                time.sleep(2)
                check(proc.poll() is None, "premature disconnect")
                disable_from_client(capture(args.output / "settings.png"))
                proc.wait(timeout=8)
                check(guest.log.read_bytes().count(b"rdpd: disabled") >= 2, "listener still enabled")
                print("PASS TLS pin, authentication, desktop input and active session revocation")


if __name__ == "__main__":
    main()
