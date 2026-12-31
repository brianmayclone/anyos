#!/usr/bin/env python3
"""Play Forger inside anyOS and record pictures and frame rates.

The guest runs the ordinary system: Forger, libgl, the graphics driver and the
kernel of the image. --put replaces single files of it with a new build.
--host-gpu shares a graphics card of the host through VirGL, which needs the
consent of its owner. Without it Mesa draws the virtual 3D card on the
processor. --software gives the guest a plain card without 3D.
"""
import math
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
import linux_gui
from qmp_mouse import pointer
from run import check

# A display of its own: other test runs use some of them at the same time.
DISPLAY = next(f":{n}" for n in range(187, 287) if not Path(f"/tmp/.X{n}-lock").exists())
FPS = re.compile(rb"\[forger/fps\][^\r\n]*?fps=(\d+) hw=(\d) game=(\d) size=(\d+x\d+)[^\r\n]*")


def fast_measurement(guest, picture, offset, tour):
    """Quiet starts after the first frame report. Exclude that warm-up interval."""
    samples = 40 if tour else 20
    start = f"forger: quiet for {samples} s".encode()
    end = b"forger: quiet is over"
    guest.wait(start, 10)
    if not tour:
        for key in ("w", "s", "w", "s"):
            # QEMU queues both the press and the release for the requested duration.
            guest.send(f"sendkey {key} 2300")
            time.sleep(5)
    guest.wait(end, 90 if tour else 45)
    picture("tour" if tour else "walked")
    log = guest.log.read_bytes()[offset:]
    before, _, buffered = log.partition(start)
    check(b"fog_dist=26)" in log, "expected the Fast preset")
    warmup = re.findall(rb"\[forger/fps\] t=(\d+)ms", before)
    check(warmup and end in buffered, "incomplete measurement window")
    quiet = buffered.partition(end)[0]
    rows = re.findall(rb"\[forger/fps\] t=(\d+)ms elapsed=(\d+) frames=(\d+) fps=(\d+) "
                      rb"hw=0 game=1 size=400x300 worst=(\d+).*? at=\(([^)]+)\)", quiet)
    check(len(rows) == quiet.count(b"[forger/fps]") == samples, "missing or extra buffered software frame reports")
    ticks, elapsed, frames, rates, worst, positions = zip(*rows)
    times = [int(warmup[-1]), *map(int, ticks)]
    check(all(a < b for a, b in zip(times, times[1:])), "frame reports out of order")
    durations = list(map(int, elapsed))
    check(min(durations) >= 1000 and all(b - a == dt for a, b, dt in zip(times, times[1:], durations)),
          "missing or invalid frame interval")
    check(all(int(n) * 1000 // dt == int(rate) for n, dt, rate in zip(frames, durations, rates)),
          "frame rate disagrees with frame count and duration")
    try:
        points = [tuple(map(float, pos.split(b","))) for pos in positions]
    except ValueError as exc:
        raise RuntimeError("invalid player position") from exc
    check(all(len(p) == 3 and all(map(math.isfinite, p)) for p in points), "invalid player position")
    if tour:
        stops = set((x, z) for x, _, z in points)
        check(len(stops) >= 3, "expected at least three different tour locations")
        detail = f"{len(stops)} distinct horizontal positions"
    else:
        # Require a reversal along the horizontal axis with the largest range.
        axis = max(tuple(zip(*points))[::2], key=lambda v: max(v) - min(v))
        steps = [b - a for a, b in zip(axis, axis[1:])]
        check(min(steps) < -0.5 and max(steps) > 0.5, "expected forward and backward movement")
        moved = sum(abs(step) > 0.5 for step in steps)
        detail = f"{moved}/{samples - 1} steps over half a block on the main axis"
    ms, count = sum(durations), sum(map(int, frames))
    print(f"Fast {'tour' if tour else 'walk'}: {count} frames in {ms} ms, {1000 * count / ms:.2f} FPS, "
          f"{sum(int(r) < 30 for r in rates)}/{samples} below 30, worst {max(map(int, worst))} ms, "
          f"{detail}", flush=True)


def check_outage(guest, picture, offset):
    """The client must rejoin without any input after losing its first server."""
    guest.wait(rb"forger: server killed, 0\b", 50)
    picture("outage")
    guest.wait(rb'forger: serving "Outage" on port 25733,', 40)
    guest.wait(rb"forger: [^\r\n]+ joined\r?\n", 90)
    guest.wait(rb"\[forger/fps\][^\r\n]* game=1 ", 20)
    picture("reconnected")
    log = guest.log.read_bytes()[offset:]
    before, _, after = log.partition(b"forger: server killed, 0")
    names = []
    for part in (before, after):
        _, serving, session = part.partition(b'forger: serving "Outage" on port 25733,')
        joined = re.search(rb"forger: ([^\r\n]+) joined\r?\n", session)
        check(serving and joined, "expected a guest on each Outage server")
        names.append(joined[1])
    check(names[0] == names[1], "the returning player name changed")
    print("Guest rejoined Outage after server restart", flush=True)


def check_trench(log):
    """Check both 3 by 8 floors during the first minute of continuous rain."""
    rows = re.findall(rb"forger: trench (\d+)s open=(\d+) covered=(\d+)\b", log)
    samples = [tuple(map(int, row)) for row in rows[:21]]
    check([t for t, _, _ in samples] == list(range(0, 61, 3)), "incomplete trench timeline")
    check(all(roof == 0 for _, _, roof in samples), "water under the glass roof")
    levels = [water for _, water, _ in samples]
    check(levels[0] == 0 and levels[-1] == 48 and 24 in levels, "expected two layers of rainwater")
    check(levels == sorted(levels), "water receded during continuous rain")
    print(f"Open trench reached 24 blocks at {levels.index(24) * 3}s and 48 at "
          f"{levels.index(48) * 3}s. Covered trench dry in all {len(samples)} samples.", flush=True)


def window():
    """Where QEMU's window lies. Without a window manager it stays where it first
    opened, in the middle of the screen by its size at that time."""
    tree = subprocess.run(["xwininfo", "-display", DISPLAY, "-root", "-tree"], capture_output=True, text=True, check=True).stdout
    found = re.search(r"qemu-system.* 1024x768\+\d+\+\d+ +\+(\d+)\+(\d+)", tree)
    check(found, f"QEMU shows no picture of 1024x768:\n{tree}")
    return f"{DISPLAY}+{found[1]},{found[2]}"


def software_gl():
    """Let QEMU draw on a private X server with Mesa's software renderer."""
    os.environ.pop("WAYLAND_DISPLAY", None)
    os.environ.update(DISPLAY=DISPLAY, SDL_VIDEODRIVER="x11", LIBGL_ALWAYS_SOFTWARE="1",
                      GALLIUM_DRIVER="llvmpipe", __GLX_VENDOR_LIBRARY_NAME="mesa",
                      __EGL_VENDOR_LIBRARY_FILENAMES="/usr/share/glvnd/egl_vendor.d/50_mesa.json")
    server = subprocess.Popen(["Xvfb", DISPLAY, "-screen", "0", "2048x1536x24", "-nolisten", "tcp"],
                              stderr=subprocess.DEVNULL)
    time.sleep(1)
    check(server.poll() is None, f"Xvfb {DISPLAY} did not start")
    return server


def main():
    cli = linux_gui.parser()
    cli.add_argument("--software", action="store_true", help="a card without 3D")
    cli.add_argument("--seconds", type=int, default=6, help="play time per view")
    cli.add_argument("--audio", action="store_true", help="record what the guest plays as sound.wav")
    cli.add_argument("--series", type=int, default=0, help="take this many pictures instead of three views")
    cli.add_argument("--loading", type=int, default=0,
                     help="so many pictures right after the start; they slow the guest down, so do not measure then")
    cli.add_argument("--menus", action="store_true", help="also show pause, settings and the start page")
    cli.add_argument("--app", help="only open this program and take a picture, to check other users of libgl")
    launch = cli.add_mutually_exclusive_group()
    launch.add_argument("--options", default="--showcase --fps-log", help="arguments of Forger")
    launch.add_argument("--check-scene-order", action="store_true",
                        help="check that --prints sets up before --train and the train runs (requires scenes)")
    launch.add_argument("--check-fast-walk", action="store_true",
                        help="walk on the CPU with buffered frame reports (requires scenes and --software)")
    launch.add_argument("--check-fast-tour", action="store_true",
                        help="measure 40 reports across open-world stops (requires scenes and --software)")
    launch.add_argument("--check-outage", action="store_true",
                        help="check automatic reconnection after a local server restart (requires scenes)")
    launch.add_argument("--check-trench", action="store_true",
                        help="check one minute of rain in open and roofed trenches (requires scenes)")
    launch.add_argument("--check-line", action="store_true",
                        help="check the railway tour without an explicit land generator (requires scenes)")
    cli.add_argument("--keys", nargs=2, action="append", default=[], metavar=("NAME", "KEYS"),
                     help="press keys, comma separated with an optional time in ms, then take a picture; "
                          "click and rclick are the buttons of the mouse, click:X:Y elsewhere, hold MS digs, wait MS waits")
    cli.add_argument("--flat-kernel", type=Path, help="flat kernel for this guest only, if the image has an older one")
    cli.add_argument("--put", nargs=2, action="append", default=[], metavar=("HOST", "GUEST"))
    cli.add_argument("--vulkan", action="store_true", help="offer Vulkan to the guest (Venus), needs --host-gpu")
    args = cli.parse_args()
    measure = args.check_fast_walk or args.check_fast_tour
    if measure:
        if not args.software or args.app or args.series or args.loading:
            cli.error("Fast measurements require --software without --app, --series or --loading")
        args.options = "--showcase --fps-log --quality=fast --seed=164 --hour=11 --size=800x600"
        args.options += " --land=1 --tour --quiet=40" if args.check_fast_tour else " --quiet=20"
    if (args.check_outage or args.check_trench) and (args.app or args.series or args.loading):
        cli.error("outage and trench checks take their own views without --app, --series or --loading")
    if args.check_outage:
        args.options = "--showcase --fps-log --outage --join=127.0.0.1 --size=800x600"
    if args.check_trench:
        args.options = "--showcase --fps-log --trench --hour=11 --size=800x600"
    if args.app and (args.check_line or args.check_scene_order):
        cli.error("scene checks require Forger and cannot be combined with --app")
    if args.check_line:
        args.options = "--showcase --fps-log --line --hour=10"
    if args.check_scene_order:
        # Setup order is fixed even when the arguments are reversed.
        args.options = "--showcase --fps-log --train --prints"
    if args.vulkan and not args.host_gpu:
        cli.error("--vulkan needs --host-gpu")
    args.venus = args.vulkan
    if args.vulkan and args.host_gpu == "nvidia":
        os.environ.setdefault("VK_DRIVER_FILES", "/usr/share/vulkan/icd.d/nvidia_icd.json")
        os.environ.setdefault("__EGL_VENDOR_LIBRARY_FILENAMES", "/usr/share/glvnd/egl_vendor.d/10_nvidia.json")
    if args.software and args.host_gpu:
        cli.error("--software and --host-gpu exclude each other")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    mine = subprocess.run(["pgrep", "-af", "qemu-system.*" + re.escape(str(ROOT))],
                          capture_output=True, text=True).stdout
    check(not mine, f"a VM of this worktree is still running: {mine}")
    disk = args.output / "guest.qcow2"
    note = Path(f"{disk}.anyos-run.json")
    for old in (disk, note):
        old.unlink(missing_ok=True)
    put = [part for pair in args.put for part in ("--put", *pair)]
    kernel = ["--put", args.flat_kernel.resolve(), "/System/kernel.bin"] if args.flat_kernel else []
    subprocess.run([sys.executable, ROOT / "tests/compat/common_base.py", "--root",
                    os.environ.get("ANYOS_BASE_ROOT", ROOT / "build/common-base"),
                    "overlay", *put, *kernel, disk], check=True)
    if args.flat_kernel:
        sys.path.insert(0, str(ROOT / "tests/compat"))
        from overlay_files import inject_esp_kernel
        base = Path(os.environ.get("ANYOS_BASE_ROOT", ROOT / "build/common-base")) / "current"
        inject_esp_kernel(base.resolve() / "anyos-uefi.img", disk, args.flat_kernel.resolve())
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Forger/" + ("CPU" if args.software else ("Vulkan " if args.vulkan else "VirGL ") + (args.host_gpu or "Mesa")))

    def card(cmd):
        at = cmd.index("-display")
        cmd[at:at + 4] = ["-display", "sdl,gl=on", "-vga", "none",
                          "-device", "virtio-vga-gl,xres=1024,yres=768"]
        return cmd

    if args.audio:
        args.audio_capture = args.output / "sound.wav"
    server = None
    if not args.software and not args.host_gpu:
        server = software_gl()
        args.adjust_qemu = card
    sockets = tempfile.TemporaryDirectory()
    qmp = sockets.name + "/qmp"
    try:
        with linux_gui.boot(args, disk, qmp=qmp) as guest:
            def picture(name):
                if not server:
                    return guest.screenshot(name)
                subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab",
                                "-video_size", "1024x768", "-i", window(), "-frames:v", "1",
                                args.output / f"verify-{name}.png"], check=True)
            def press():
                for name, keys in args.keys:
                    for key in keys.split(","):
                        if key.startswith("wait"):
                            # A key held for N ms keeps the next one back for 2 N.
                            time.sleep(int(key.split()[1]) / 1000)
                            continue
                        if key.startswith("hold"):
                            # hold MS keeps the left button down, to dig.
                            with pointer(guest, qmp) as mouse:
                                mouse((450, 380), "left-down")
                                time.sleep(int(key.split()[1]) / 1000)
                                mouse((450, 380), "left-up")
                            continue
                        if key.startswith(("click", "rclick")):
                            button = "right" if key[0] == "r" else "left"
                            at = [int(n) for n in key.split(":")[1:]] or (450, 380)
                            with pointer(guest, qmp) as mouse:
                                mouse(at, button + "-down", button + "-up")
                            continue
                        guest.send("sendkey " + key)
                        time.sleep(0.2 + (int(key.split()[1]) / 1000 if " " in key else 0))
                    time.sleep(1)
                    picture(name)

            picture("desktop")
            if args.app:
                guest.enter(args.app)
                time.sleep(args.seconds)
                picture("app")
                press()
                check(b"hw=true" in guest.log.read_bytes() or not args.host_gpu, "libgl found no driver")
                check(not re.search(rb"EXCEPTION:|Thread Crash Report|PANIC", guest.log.read_bytes()),
                      "guest diagnostic")
                return
            try:
                # A busy host sometimes doubles a key. Then type again.
                for _ in range(3):
                    launch_offset = guest.log.stat().st_size
                    guest.enter("/Applications/Forger.app " + args.options)
                    for i in range(args.loading):
                        picture(f"loading{i}")
                        time.sleep(0.2)
                    seen = guest.wait(FPS.pattern + rb"|EXCEPTION:|Thread Crash Report|PANIC: |"
                                      rb"ermission denied|not found: /App|sys_spawn: FAILED", 45)
                    if b"FAILED" not in seen and b"not found" not in seen:
                        break
                check(FPS.search(seen), f"Forger did not start, see {guest.log}")
            finally:
                if not measure:
                    picture("start")
            views = [("view", ()), ("turned", ("right 500",)), ("walked", ("w 1500",))]
            if measure:
                fast_measurement(guest, picture, launch_offset, args.check_fast_tour)
                views = []
            elif args.check_outage:
                check_outage(guest, picture, launch_offset)
                views = []
            elif args.check_trench:
                for second in (30, 60):
                    guest.wait(rf"forger: trench {second}s open=\d+ covered=\d+\r?\n".encode(), 90)
                    picture(f"rain{second}")
                check_trench(guest.log.read_bytes()[launch_offset:])
                views = []
            elif args.series:
                views = [(f"series{i}", ()) for i in range(args.series)]
            for name, keys in views:
                for key in keys:
                    guest.send("sendkey " + key)
                begin = guest.log.stat().st_size
                time.sleep(args.seconds)
                picture(name)
                found = FPS.findall(guest.log.read_bytes()[begin:])
                check(found, "Forger reports no frames")
                rates = [int(f[0]) for f in found]
                print(name, "median fps", median(rates), rates, "hw", found[-1][1].decode(),
                      found[-1][3].decode(), flush=True)
            if args.check_line or args.check_scene_order:
                log = guest.log.read_bytes()[launch_offset:]
            if args.check_line:
                line = re.search(rb"forger: line from .*?, (\d+) trains, (\d+) views", log)
                check(line and int(line[1]) > 0 and int(line[2]) >= 3,
                      "the railway tour needs a station, a train and at least three views")
            if args.check_scene_order:
                prints = log.find(b"[forger/prints] walks at ")
                check(prints >= 0, "missing --prints setup, check the scenes feature")
                vehicles = log.find(b"forger: vehicle ")
                check(vehicles > prints, "expected --train setup after --prints")
                check(re.search(rb"forger: second [0-9]+ engine at -?[0-9]+ ", log[vehicles:]),
                      "the train scene did not control playback")
            press()
            if args.menus:
                # The keyboard reaches everything: tab moves on, space presses.
                for name, keys in [("pause", ("esc",)), ("settings", ("tab", "tab", "spc")),
                                   ("paused", ("esc",)), ("resumed", ("esc",)),
                                   ("title", ("esc", "down", "down", "down", "ret")),
                                   ("worlds", ("ret", "o", "l", "a")), ("campaign", ("esc", "down", "ret")),
                                   ("together", ("esc", "down", "down", "ret"))]:
                    for key in keys:
                        guest.send("sendkey " + key)
                        time.sleep(0.3)
                    time.sleep(1)
                    picture(name)
            check(not re.search(rb"EXCEPTION:|Thread Crash Report|PANIC", guest.log.read_bytes()),
                  "guest diagnostic")
    finally:
        sockets.cleanup()
        if server:
            server.terminate()
            server.wait(timeout=10)
        for old in (disk, note):
            old.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
