#!/usr/bin/env python3
"""A macOS program records. The microphone of the machine is a file with a tone,
no device of the host is used. anyOS asks each time; the test allows three
recordings with the mouse and refuses the last one."""
import array
import math
import os
from pathlib import Path
import subprocess
import sys
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/recording")
from PIL import Image
from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check

ALLOW = (0x15, 0x6d, 0xe1)
cli = parser()
cli.add_argument("--base", type=Path, default=ROOT / "current")
cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
cli.add_argument("--root", type=Path, required=True, help="libraries built by system/mxe/libraries.py")
cli.add_argument("--arm64", action="store_true", help="libraries and program are for ARM64")
cli.add_argument("--program", type=Path, required=True, help="built from tests/mxe/record.m")
args = cli.parse_args()
args.output = args.output.resolve()
args.output.mkdir(parents=True)
disk = args.output / "test.qcow2"
root = "/System/mxe/root-arm64" if args.arm64 else "/System/mxe/root"
overlay(args.base.resolve(strict=True), disk, [
    (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"),
    (args.program.resolve(strict=True), "/Users/Shared/mxe/record"),
    *((p.resolve(), f"{root}/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])

# The right side is upside down, so the program can tell the sides apart.
sound = args.output / "sound"
subprocess.run([sys.executable, Path(__file__).parents[1] / "audio/synthetic.py", sound], check=True)
one = [round(10000 * math.sin(math.tau * i / 48)) for i in range(48)]
(sound / "tone.raw").write_bytes(array.array("h", [v for s in one for v in (s, -s)]).tobytes() * 60000)
os.environ["ALSA_CONFIG_PATH"] = str(sound / "alsa.conf")
args.adjust_qemu = lambda command: command + [
    "-audiodev", "alsa,id=pcm,in.dev=synth,out.dev=silent,in.frequency=48000,in.channels=2,in.format=s16",
    "-device", "intel-hda", "-device", "hda-duplex,audiodev=pcm,mixer=on"]

q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=4, online=False, standard_user=True) as guest:
    guest.open_terminal()
    with pointer(guest, q) as mouse:
        def answer(name, allow):
            """Click on a button of the question, once it is on the screen."""
            for _ in range(40):
                time.sleep(.5)
                guest.screenshot(name)
                picture = Image.open(args.output / f"verify-{name}.png").convert("RGB")
                w, h = picture.size
                pixels = picture.load()
                blue = [(x, y) for y in range(h // 2) for x in range(w) if pixels[x, y] == ALLOW]
                if len(blue) > 1000:
                    left, top = min(x for x, _ in blue), min(y for _, y in blue)
                    time.sleep(.7)  # The button does not react at once, against accidents.
                    mouse((left + (60 if allow else -60), top + 15), "left-down", "left-up")
                    return
            check(False, f"no question for {name}")

        if args.arm64:
            guest.enter("export MXE_ARCH=arm64")
        run = "mxe run /Users/Shared/mxe/record"
        guest.enter(run)
        for name in ("unit", "queue", "device"):
            answer(name, True)
        guest.wait(rb"record: 3\d checks, 0 failures", 40)
        guest.enter(run + " 8")
        answer("refused", False)
        guest.wait(rb"record: silence, \d+ checks, 0 failures", 40)
print("PASS recording with the consent of the user, silence without it", flush=True)
