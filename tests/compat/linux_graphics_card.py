#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Ordinary Linux programs draw with a Vulkan driver that is made for Windows (#3105).

    python3 tests/compat/linux_graphics_card.py --disk IMAGE --service graphics-service.exe \\
        --driver vulkan.dll --as-card DLL --output DIR

Debian's vulkaninfo, vkcube and glxgears run unchanged. They know nothing of the card, only
the Vulkan library that LXE offers them, see docs/graphics-api.md. IMAGE needs the packages of
`lxe vulkan --setup` and mesa-utils. The test reads the name of the device, compares pictures
of the screen and takes the frame rates that the programs report.

Here a driver for the processor claims to be a card, so this says nothing about a real one.
tests/drivers/nt/card.py --linux-programs calls prove() with a real card.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

from run import check

PROCESSOR = re.compile(r"llvmpipe|lavapipe|softpipe|swrast|software|swiftshader", re.I)
WORKER = b"wxe spawn: '/System/bin/graphics-service.exe'"
WORKER_THREAD = WORKER + rb" -> T(\d+) "
CUBE_PICTURES = 3000


def frame(guest, name):
    """Size and pixels of the screen."""
    path = guest.log.with_name(name + ".ppm")
    guest.send(f'screendump "{path}"')
    head, _, pixels = path.read_bytes().partition(b"\n255\n")
    path.unlink()
    return tuple(map(int, head.split()[1:3])), pixels


def changed(a, b):
    """Number of pixels that differ."""
    return sum(a[i:i + 3] != b[i:i + 3] for i in range(0, len(a), 3)) if a != b else 0


def device_name(said, model):
    """The card behind the device of anyOS. Nothing else counts."""
    # Remove just the outer Zink wrapper. Device names can contain parentheses.
    wrapped = re.fullmatch(r"zink \((.+)\)", said, re.I)
    found = re.fullmatch(r"Virtio-GPU Venus \((.+)\)", wrapped[1] if wrapped else said)
    check(found, f"not the device of anyOS but {said!r}")
    check(model or not PROCESSOR.search(found[1]), f"the processor has drawn: {said!r}")
    return found[1]


def renderer_name(text, name, model):
    """Check the application's own renderer, independently of any session probe."""
    found = re.findall(r"(?:GL_RENDERER[ \t]*[=:]|OpenGL renderer string:)[ \t]*([^\r\n]+)", text)
    check(found and found[-1].lower().startswith("zink ("), f"expected Zink, got {found[-1:]}")
    renderer = found[-1].strip()
    check(device_name(renderer, model) == name, "another device than vulkaninfo")
    return renderer


def summary(text, model):
    """First device of vulkaninfo, which is the one that programs take."""
    devices = re.findall(r"deviceType\s*=\s*PHYSICAL_DEVICE_TYPE_(\w+)[\s\S]*?deviceName\s*=\s*([^\r\n]+)", text)
    check(devices, "vulkaninfo names no device")
    kind, name = devices[0]
    check(kind != "CPU", f"vulkaninfo: the first device is a processor, {name}")
    return device_name(name.strip(), model), kind


def moving(guest, name, left, wanted):
    """Two pictures of a running program that differ, of which `wanted` says that they are its."""
    before = None
    while left() > 5:
        size, now = frame(guest, name)
        if wanted(now):
            if before is not None and (count := changed(before, now)) > 500:
                guest.screenshot(name)
                return count
            before = now
        time.sleep(.3)
    guest.screenshot(name + "-failed")
    raise TimeoutError(f"{name}: no moving picture, see {guest.log}")


def cube(pixels):
    """The grey of its background, linear or sRGB."""
    return pixels.count(b"\x33" * 3) + pixels.count(b"\x7c" * 3) > 50000


def gears(pixels):
    """The gears have a black background. The wallpaper also contains RGB."""
    if pixels.count(b"\0\0\0") < 30000:
        return False
    def strong(i):
        return sum(1 for p in range(0, len(pixels) - 2, 21)
                   if pixels[p + i] > 90 and pixels[p + i] > 2 * max(pixels[p + (i + 1) % 3], pixels[p + (i + 2) % 3]))
    return all(strong(i) > 150 for i in range(3))


def seconds(text):
    """From the first picture of a window to the end of its program, by the clock of the kernel."""
    begin = re.search(r"first_present[^\r\n]*size=500x500\b", text)
    check(begin, "vkcube: no window")
    # Some compositor messages have no timestamp. Use the last known
    # time at or before presentation so a late log line cannot inflate FPS.
    starts = re.findall(r"(?m)^\[(\d+)\] ", text[:begin.start()])
    ends = re.findall(r"(?m)^\[(\d+)\] lxe exit:", text[begin.end():])
    check(starts and ends and int(ends[-1]) > int(starts[-1]), "vkcube: no times in the log")
    return (int(ends[-1]) - int(starts[-1])) / 1000


def killed(guest, left):
    """A program that is ended from outside while it draws cannot give anything back itself."""
    def living():
        log = guest.log.read_bytes()
        gone = set(re.findall(rb"lxe exit: tid=(\d+) ", log))
        return [int(t) for t in re.findall(WORKER_THREAD, log) if t not in gone]

    begin = guest.log.stat().st_size
    guest.enter("lxe gui --user /usr/bin/env vblank_mode=0 /usr/bin/glxgears -info &")
    guest.wait(rb"\d+ frames in [\d.]+ seconds", max(5, left()))
    new = guest.log.read_bytes()[begin:]
    program = re.search(rb"execve: tid=(\d+) linux='/usr/bin/glxgears'", new)
    check(program, "the glxgears to kill did not start")
    with_it = living()
    guest.key("ctrl-f1")  # the terminal in front
    time.sleep(.5)
    guest.command(f"kill {program[1].decode()}", max(5, min(20, left())))
    end = time.monotonic() + 10
    while len(living()) >= len(with_it) and time.monotonic() < end:
        time.sleep(.3)
    check(len(living()) == len(with_it) - 1, f"killed glxgears: workers {with_it} before, {living()} after")
    guest.enter("lxe vulkan")
    # The killed one ends in the background, perhaps only now.
    after = guest.wait(rb"deviceName[\s\S]*?" + guest.done, max(5, left())).decode(errors="replace")
    return f"glxgears killed while it drew: its worker has ended, {summary(after, True)[0]} still there"


def registration_times(log):
    """Guest milliseconds from each Windows launch request to registration."""
    start = None
    pattern = (rb"(?m)^\[(\d+)\] \[(?:OK|WARN)\] Graphics service: "
               rb"(starts with the Windows driver|the Windows driver does not work|Vulkan is ready)")
    for event in re.finditer(pattern, log):
        now = int(event[1])
        if event[2].startswith(b"starts"):
            start = now
        else:
            if start is not None and event[2] == b"Vulkan is ready" and now >= start:
                yield now - start
            start = None


def prove(guest, output, left=lambda: 90, model=False, photos=True, i386=False):
    """Runs the programs. Returns what they have shown, and raises at the first thing that is wrong.

    A photo stops the guest for a moment. Without them waits can be measured, but nobody sees
    whether the pictures are right."""
    said = []

    def note(text):
        said.append(text)
        print("LXE", text, flush=True)

    def workers():
        return guest.log.read_bytes().count(WORKER)

    def own_worker(before, name):
        # The service replaces each worker that a program takes.
        end = time.monotonic() + 5
        while workers() <= before and time.monotonic() < end:
            time.sleep(.3)
        check(workers() > before, f"{name}: not through the service for the card")

    def finish(name):
        text = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), max(5, left()))
        (output / f"{name}.log").write_bytes(text)
        check(re.search(guest.done, text), f"{name}: unsuccessful exit, see {name}.log")
        return text.decode(errors="replace")

    guest.enter("lxe vulkan")
    try:
        name, kind = summary(finish("vulkaninfo"), model)
    finally:
        # A caller may give up at 15 s, before the service's 30 s deadline.
        # Keep collecting timing evidence, but preserve the client's failure.
        end = time.monotonic() + 20
        while True:
            log = guest.log.read_bytes()
            start = log.rfind(b"Graphics service: starts with the Windows driver")
            done = max(log.rfind(b"Graphics service: Vulkan is ready"),
                       log.rfind(b"the Windows driver does not work"))
            if start <= done or model:
                break
            if time.monotonic() >= end or left() <= 1:
                note("Windows graphics service registration still pending")
                break
            time.sleep(.5)
        for ms in registration_times(log):
            note(f"Windows graphics service registration: {ms} ms" +
                 (" (over 15 s)" if ms > 15000 else ""))
    note(f"vulkaninfo: {name} ({kind})")

    def differ(count):
        return f"{count} pixels differ between two" if photos else "no photo"

    before, count = workers(), 0
    timed = f"lxe gui --user /usr/bin/vkcube --suppress_popups --present_mode 0 --c {CUBE_PICTURES}"
    if photos:
        guest.enter("lxe gui --user /usr/bin/vkcube --suppress_popups")
        count = moving(guest, "vkcube", left, cube)
        guest.key("esc")
        text = finish("vkcube")
    else:
        guest.enter(timed)
        text = finish("vkcube-rate")
    chosen = re.search(r"Selected GPU \d+: ([^\r\n]+?), type: (\w+)", text)
    check(chosen and chosen[2] != "Cpu", "vkcube: no card selected")
    check(device_name(chosen[1], model) == name, "vkcube: another device than vulkaninfo")
    own_worker(before, "vkcube")
    # A card may draw them all before the first picture of the screen, so this run is only for the time.
    if photos:
        guest.enter(timed)
        text = finish("vkcube-rate")
    rate = CUBE_PICTURES / seconds(text)
    note(f"vkcube: {rate:.0f} pictures per second, {differ(count)}, {chosen[2]}")

    def run_gears(label, program):
        before = workers()
        guest.enter(f"lxe gui --user /usr/bin/env vblank_mode=0 /usr/bin/{program} -info")
        count = moving(guest, label, left, gears) if photos else 0
        # The card benchmark skips the warm-up interval. Keep its renderer line.
        warmup = b"" if model and photos else guest.wait(rb"\d+ frames in [\d.]+ seconds", max(5, left()))
        line = guest.wait(rb"\d+ frames in [\d.]+ seconds = *[\d.]+ FPS", max(5, left()))
        guest.key("esc")
        tail = finish(label)
        text = (warmup + line).decode(errors="replace") + tail
        (output / f"{label}.log").write_text(text)
        renderer = renderer_name(text, name, model)
        own_worker(before, label)
        fps = re.findall(r"([\d.]+) FPS", line.decode(errors="replace"))[-1]
        note(f"{label}: {fps} pictures per second on {renderer}, {differ(count)}")

    run_gears("glxgears", "glxgears")
    if i386:
        run_gears("glxgears32", "glxgears.i386-linux-gnu")
        text = guest.command("lxe gui --user --software /usr/bin/glxinfo.i386-linux-gnu -B", expected_status=0)
        check(b"OpenGL renderer string: llvmpipe" in text, "unexpected i386 software renderer")
        note("glxinfo i386 --software: llvmpipe")

    if model:
        note(killed(guest, left))

    log = guest.log.read_bytes()
    check(b"Graphics service: starts with the Windows driver" in log, "the service for the card was not started")
    check(b"the Windows driver does not work" not in log, "the processor has stepped in")
    note("PASS Vulkan and GLX")
    return said


def script_first(guest, output):
    """The first launch after registration can be a script with no GL imports."""
    from linux_zink_lifetime import waited_for_probe

    renderers = []
    for label, program in (("cold", "/opt/start-gl"), ("direct", "/usr/bin/glxinfo -B"),
                           ("warm", "/opt/start-gl")):
        data = guest.command("lxe gui --user " + program, expected_status=0, timeout=160)
        (output / f"script-{label}.log").write_bytes(data)
        match = re.search(rb"OpenGL renderer string: ([^\r\n]+)", data)
        check(match, f"missing {label} renderer")
        print("GL", label, match[1].decode(errors="replace"), flush=True)
        renderers.append(match[1])
        if label == "cold":
            check(waited_for_probe(data, b"/bin/sh"), "script skipped first probe")
    check(renderers[0].startswith(b"zink (Virtio-GPU Venus (") and len(set(renderers)) == 1,
          "renderer depends on launch order")
    custom = guest.command("lxe gui --user /usr/bin/env LIBGL_ALWAYS_SOFTWARE=1 /opt/start-gl",
                           expected_status=0)
    check(b"CHOICE software=1 driver=unset loader=unset" in custom and
          b"OpenGL renderer string: llvmpipe" in custom, "overrode explicit software setting")


def fallback(guest):
    """Make Vulkan unavailable to the session helper on the disposable model."""
    text = guest.command("lxe gui --user --software /usr/bin/env -u LIBGL_ALWAYS_SOFTWARE "
                         "VK_ICD_FILENAMES=/missing LXE_TRY_ZINK=1 LXE_GL_ONLY=1 "
                         "/usr/local/bin/lxe-tray-session /usr/bin/glxinfo -B", expected_status=0)
    check(b"Zink unavailable" in text, "missing ICD did not trigger the fallback")
    check(b"OpenGL renderer string: llvmpipe" in text, "no software GL after Zink failure")
    check(text.count(b"linux='/usr/bin/glxinfo'") == 1, "expected one application launch")


def applications(guest, output, name):
    """Check Mesa's EGL client and a separate GL benchmark."""
    for label, command in (("es2_info", "/usr/bin/es2_info.x86_64-linux-gnu"),
                           ("glmark2", "/usr/bin/glmark2 -b build:duration=2.0"),
                           ("glmark2-stencil", "/usr/bin/glmark2 --visual-config stencil=8 -b build:duration=2.0")):
        data = guest.command("lxe gui --user " + command, expected_status=0)
        (output / (label + ".log")).write_bytes(data)
        plain = re.sub(rb"\x1b\[[0-9;]*m", b"", data)
        renderer = renderer_name(plain.decode(errors="replace"), name, True)
        if label.startswith("glmark2"):
            stencil = b"8" if label == "glmark2-stencil" else b"0"
            check(re.search(rb"Surface Config:[^\r\n]*depth=24 stencil=" + stencil + rb"\b", plain),
                  f"{label}: wrong depth/stencil format")
            check(re.search(rb"glmark2 Score: +[1-9]\d*", plain), "glmark2 did not finish its scene")
        print("LXE", label, renderer, flush=True)


def main():
    from linux_gui import boot
    from overlay_files import inject, inject_esp_kernel
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("disk", "service", "driver", "as-card", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--kernel", type=Path, help="instead of the one in the image")
    parser.add_argument("--apps", action="store_true", help="also check es2_info and glmark2")
    parser.add_argument("--sleeping-service", action="store_true", help="use windows_graphics_sleep.c as --service")
    parser.add_argument("--stall", type=Path, help="run only the idle restart test with linux_zink_stall.c built as libGL.so.1")
    parser.add_argument("--indirect-fb", type=Path, help="linux_glx.c built with -lGL -lX11")
    parser.add_argument("--i386", action="store_true", help="also check a multiarch image with Mesa's i386 tools")
    parser.add_argument("--fresh", action="store_true", help="nobody has used the image yet")
    parser.add_argument("--file", action="append", default=[], metavar="FILE=PATH", help="a further file and its place in the guest")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.disk.resolve(strict=True)
    folder = "/System/var/wxe/drive_c/anyos-test/"
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        work = Path(tmp)
        guest_disk = work / "guest.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", disk, guest_disk], check=True)
        about, running = work / "driver.json", work / "nt.running"
        about.write_text(json.dumps({"file_format_version": "1.0.0", "ICD": {"library_path": ".\\driver.dll", "api_version": "1.3.0"}}))
        running.write_text("name=test\nvulkan=C:\\anyos-test\\driver.json\n")
        files = [(args.service, "/System/bin/graphics-service.exe"), (args.as_card, folder + "driver.dll"),
                 (args.driver, folder + "real.dll"), (about, folder + "driver.json"), (running, "/System/Drivers/nt.test")]
        files += [(Path(name), path) for name, path in (f.split("=", 1) for f in args.file)]
        if not args.stall and not args.sleeping_service:
            script = work / "start-gl"
            script.write_text('#!/bin/sh\necho "CHOICE software=${LIBGL_ALWAYS_SOFTWARE-unset} '
                              'driver=${GALLIUM_DRIVER-unset} loader=${MESA_LOADER_DRIVER_OVERRIDE-unset}"\n'
                              'exec /usr/bin/glxinfo -B\n')
            script.chmod(0o755)
            files.append((script, "/System/var/lxe/rootfs/opt/start-gl"))
        if args.stall:
            files.append((args.stall.resolve(strict=True), "/System/var/lxe/rootfs/opt/stuck/libGL.so.1"))
        if args.indirect_fb:
            files.append((args.indirect_fb.resolve(strict=True), "/System/var/lxe/rootfs/opt/glx-fb"))
        if args.kernel:
            flat = work / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.kernel.resolve(strict=True), flat], check=True)
            files.append((flat, "/System/kernel.bin"))
        inject(disk, guest_disk, files)
        if args.kernel:
            inject_esp_kernel(disk, guest_disk, flat)
        with boot(args, guest_disk, fresh=args.fresh) as guest:
            if args.fresh:
                guest.command("wxe setup", expected_status=0)
            without = guest.command("lxe gui --user /usr/bin/glxinfo -B", expected_status=0)
            check(b"OpenGL renderer string: llvmpipe" in without, "without a card OpenGL is not on Mesa's own renderer")
            if args.indirect_fb:
                fb = guest.command("lxe gui --user --indirect /opt/glx-fb --indirect-fb", expected_status=0)
                (args.output / "indirect.log").write_bytes(fb)
                for marker in (b"GLX FBConfig 0x42 stencil=0", b"GLX direct=0", b"LXE_GLX_OK"):
                    check(marker in fb, f"indirect GLX missing {marker!r}")
            # The system writes its own note at the start, and here it finds no card.
            guest.command("cp /System/Drivers/nt.test /System/Drivers/nt.running", expected_status=0)
            if args.sleeping_service:
                from graphics_start_timeout import exercise
                return exercise(guest, WORKER, moving, gears)
            if args.stall:
                from linux_zink_lifetime import exercise
                return exercise(guest, args.output, WORKER, moving, gears)
            script_first(guest, args.output)
            fallback(guest)
            end = time.monotonic() + (360 if args.i386 else 180)
            prove(guest, args.output, lambda: end - time.monotonic(), model=True, i386=args.i386)
            if args.apps:
                name, _ = summary((args.output / "vulkaninfo.log").read_text(errors="replace"), True)
                applications(guest, args.output, name)
            print("LXE model PASS", flush=True)


if __name__ == "__main__":
    sys.exit(main())
