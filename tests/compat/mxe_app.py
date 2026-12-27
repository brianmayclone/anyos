#!/usr/bin/env python3
"""Starts an installed macOS application and follows a list of steps:
  wait SECONDS | until FILE SECONDS (it exists on this computer) | expect REGEX | click X Y | right X Y | double X Y | move X Y | drag X Y X Y | wheel X Y up|down COUNT | key NAME...
  type TEXT | text TEXT (without return) | shot NAME
  allow NAME (the recording for which anyOS asks, with --microphone)
  live FILE SECONDS (steps that are added to this file while the guest runs, up to the line "end" or until none came for so long;
    FILE.done holds the number of the finished ones)
Coordinates are pixels of the screen, 1024x768 without GUEST_SCREEN.

Without --host, --command and --root the guest uses what its image contains, and
without --app and --run nothing is started, so the steps can go the way of a user:
open a disk image in Finder, install it, start it from the Dock."""
import os
from pathlib import Path
import shlex
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/application")
from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from synthetic_microphone import answer, microphone

cli = parser()
cli.add_argument("--base", type=Path, default=ROOT / "current")
cli.add_argument("--host", type=Path, help="mxe-host executable")
cli.add_argument("--command", type=Path, help="mxe command of anyOS")
cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
cli.add_argument("--root", type=Path, help="libraries built by system/mxe/libraries.py")
cli.add_argument("--root-arm64", type=Path, help="the same for ARM64, then the ARM64 code of the application runs")
cli.add_argument("--app", type=Path, help="application folder")
cli.add_argument("--file", action="append", default=[], help="SOURCE=TARGET, one more file for the guest")
cli.add_argument("--run", help="command line; otherwise the program of --app")
cli.add_argument("--cpus", type=int, default=2)
cli.add_argument("--online", action="store_true")
cli.add_argument("--audio-capture", type=Path, help="WAV file for the sound of the guest")
cli.add_argument("--keep", action="store_true", help="the disk of the test keeps what the guest writes")
cli.add_argument("--microphone", action="store_true", help="the guest hears a tone of 1 kHz")
cli.add_argument("--netdev", help="an isolated network of the test, as QEMU takes it")
cli.add_argument("--venus", action="store_true", help="with --host-gpu: programs of the guest reach Vulkan of the card. QEMU needs RENDER_SERVER_EXEC_PATH")
cli.add_argument("steps", type=Path, help="file with one step in each line")
args = cli.parse_args()
base = args.base.resolve(strict=True)
args.output = args.output.resolve()
args.output.mkdir(parents=True)


def live(path, patience):
    """The lines of a file that grows during the test."""
    path, count, end = Path(path), 0, time.monotonic() + patience
    while time.monotonic() < end:
        text = path.read_text() if path.exists() else ""
        lines = text[:text.rfind("\n") + 1].splitlines()
        if len(lines) == count:
            time.sleep(.2)
            continue
        if lines[count].strip() == "end":
            return
        yield lines[count]
        count += 1
        Path(f"{path}.done").write_text(f"{count}\n")
        end = time.monotonic() + patience


def steps(path):
    for line in path.read_text().splitlines():
        words = shlex.split(line, comments=True)
        if words and words[0] == "live":
            yield from live(words[1], float(words[2]))
        else:
            yield line


app = args.app and args.app.resolve(strict=True)
disk = args.output / "test.qcow2"
overlay(base, disk, [
    *((p.resolve(strict=True), target) for p, target in ((args.host, "/System/mxe/bin/mxe-host"), (args.command, "/System/bin/mxe"),
                                                         (args.anyui, "/Libraries/libanyui.so")) if p),
    *((Path(source).resolve(strict=True), target) for source, target in (f.split("=", 1) for f in args.file)),
    *([(app, f"/Applications/{app.name}")] if app else []),
    *((p.resolve(), f"/System/mxe/{name}/{p.relative_to(root)}") for root, name in ((args.root, "root"), (args.root_arm64, "root-arm64")) if root
      for p in sorted(root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
args.persistent_overlay = args.keep
if args.microphone:
    args.adjust_qemu = lambda command: command + microphone(args.output / "sound")
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=args.cpus, online=args.online, standard_user=True) as guest:
    if app or args.run:
        guest.open_terminal()
        if args.root_arm64:
            guest.enter("export MXE_ARCH=arm64")
        guest.enter(args.run or f'mxe run "/Applications/{app.name}/Contents/MacOS/{app.stem}"')
    with pointer(guest, q) as mouse:
        for line in steps(args.steps):
            step = shlex.split(line, comments=True)
            if not step:
                continue
            what, rest = step[0], step[1:]
            if what == "wait":
                time.sleep(float(rest[0]))
            elif what == "until":
                end = time.monotonic() + float(rest[1])
                while not os.path.exists(rest[0]):
                    if time.monotonic() > end:
                        guest.screenshot("late")
                        raise SystemExit(f"too late: {line}")
                    time.sleep(.5)
            elif what == "expect":
                guest.wait(rest[0].encode(), float(rest[1]) if len(rest) > 1 else 20)
            elif what in ("click", "double", "move", "right"):
                mouse((int(rest[0]), int(rest[1])), *(["right-down", "right-up"] if what == "right" else ["left-down", "left-up"] * "move click double".split().index(what)))
                time.sleep(.4)
            elif what == "wheel":
                mouse((int(rest[0]), int(rest[1])), *([f"wheel-{rest[2]}"] * int(rest[3])))
            elif what == "drag":
                x, y, to_x, to_y = map(int, rest)
                mouse((x, y), "left-down")
                for n in range(1, 21):
                    mouse((x + (to_x - x) * n // 20, y + (to_y - y) * n // 20))
                    time.sleep(.03)
                mouse((to_x, to_y), "left-up")
                time.sleep(.4)
            elif what == "key":
                for k in rest:
                    guest.key(k)
            elif what == "type":
                guest.enter(rest[0])
            elif what == "text":
                guest.text(rest[0])
            elif what == "allow":
                answer(guest, mouse, args.output, rest[0])
            elif what == "shot":
                guest.screenshot(rest[0])
            else:
                raise SystemExit(f"unknown step: {line}")
    if args.keep:
        time.sleep(8)  # by then the guest has written everything
    print("PASS all steps", flush=True)
