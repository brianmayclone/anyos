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
    found = re.search(r"Venus \((.+)\)", said)
    check(found, f"not the device of anyOS but {said!r}")
    check(model or not PROCESSOR.search(found[1]), f"the processor has drawn: {said!r}")
    return found[1]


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
    """Plenty of red, green and blue at once"""
    def strong(i):
        return sum(1 for p in range(0, len(pixels) - 2, 21)
                   if pixels[p + i] > 90 and pixels[p + i] > 2 * max(pixels[p + (i + 1) % 3], pixels[p + (i + 2) % 3]))
    return all(strong(i) > 150 for i in range(3))


def seconds(text):
    """From the first picture of a window to the end of its program, by the clock of the kernel."""
    begin = re.search(r"first_present[^\r\n]*size=500x500", text)
    check(begin, "vkcube: no window")
    times = [int(t) for t in re.findall(r"(?m)^\[(\d+)\] ", text[begin.end():])]
    check(len(times) > 1 and times[-1] > times[0], "vkcube: no times in the log")
    return (times[-1] - times[0]) / 1000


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


def prove(guest, output, left=lambda: 90, model=False, photos=True):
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
        return text.decode(errors="replace")

    guest.enter("lxe vulkan")
    name, kind = summary(finish("vulkaninfo"), model)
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

    before = workers()
    # LXE has Mesa translate OpenGL to Vulkan if a card does the work.
    guest.enter("lxe gui --user /usr/bin/env vblank_mode=0 /usr/bin/glxgears -info")
    count = moving(guest, "glxgears", left, gears) if photos else 0
    guest.wait(rb"\d+ frames in [\d.]+ seconds", max(5, left()))
    rate = guest.wait(rb"\d+ frames in [\d.]+ seconds = *[\d.]+ FPS", max(5, left())).decode(errors="replace")
    guest.key("esc")
    finish("glxgears")
    text = guest.log.read_bytes().decode(errors="replace")
    renderer = re.findall(r"GL_RENDERER\s*= ([^\r\n]+)", text)
    check(renderer and "zink" in renderer[-1].lower(), f"glxgears: not through Vulkan but on {renderer[-1:]}")
    check(device_name(renderer[-1], model).startswith(name[:20]), "glxgears: another device than vulkaninfo")
    own_worker(before, "glxgears")
    fps = re.findall(r"([\d.]+) FPS", rate)[-1]
    note(f"glxgears: {fps} pictures per second on {renderer[-1].strip()}, {differ(count)}")

    if model:
        note(killed(guest, left))

    log = guest.log.read_bytes()
    check(b"Graphics service: starts with the Windows driver" in log, "the service for the card was not started")
    check(b"the Windows driver does not work" not in log, "the processor has stepped in")
    note("PASS")
    return said


def main():
    from linux_gui import boot
    from overlay_files import inject, inject_esp_kernel
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("disk", "service", "driver", "as-card", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--kernel", type=Path, help="instead of the one in the image")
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
            # The system writes its own note at the start, and here it finds no card.
            guest.command("cp /System/Drivers/nt.test /System/Drivers/nt.running", expected_status=0)
            end = time.monotonic() + 180
            prove(guest, args.output, lambda: end - time.monotonic(), model=True)


if __name__ == "__main__":
    sys.exit(main())
