#!/usr/bin/env python3
"""Texts of several lines in a macOS program are edited by keyboard and by the
program itself."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/texts")
from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer
from run import check

cli = parser()
cli.add_argument("--base", type=Path, default=ROOT / "current")
cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
cli.add_argument("--root", type=Path, required=True, help="libraries built by system/mxe/libraries.py")
cli.add_argument("--tests", type=Path, required=True, help="programs built from tests/mxe")
cli.add_argument("--origin", type=int, nargs=2, default=(80, 358), help="upper left corner of the contents on the screen")
args = cli.parse_args()
base = args.base.resolve(strict=True)
args.output = args.output.resolve()
args.output.mkdir(parents=True)
disk = args.output / "test.qcow2"
overlay(base, disk, [
    (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"),
    *([(args.anyui.resolve(strict=True), "/Libraries/libanyui.so")] if args.anyui else []),
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("editor",)),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/editor window")
    guest.wait(rb"texts ready[\s\S]*first_present tid=\d+ win=\d+ size=420x330|first_present tid=\d+ win=\d+ size=420x330[\s\S]*texts ready", 30)
    time.sleep(1.5)
    guest.screenshot("start")
    with pointer(guest, q) as mouse:
        left, top = args.origin

        def at(x, y):
            mouse((left + x, top + y), "left-down", "left-up")

        def expect(text):
            guest.wait(text.encode(), 5)

        # Behind the first line, then a second one with an umlaut (German keyboard).
        at(300, 34)
        for k in ("ret", "a", "semicolon", "b"):
            guest.key(k)
        expect("text Grüße 😀|aöb.")
        guest.key("up")
        guest.key("home")
        guest.key("delete")
        expect("text rüße 😀|aöb.")
        guest.key("shift-end")
        # The button takes the focus, so the program learns what is selected.
        at(65, 300)
        expect("text RÜSSE 😀|aöb.")
        for _ in range(8):
            at(165, 300)
            expect("added")
        # Nothing can be typed here.
        at(200, 200)
        guest.key("x")
        time.sleep(.5)
        guest.screenshot("end")
        check(b"x." not in guest.log.read_bytes().rsplit(b"added", 1)[1], "a text was changed that cannot be edited")
    print("PASS typing, selecting, texts of the program", flush=True)
