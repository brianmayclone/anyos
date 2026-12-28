#!/usr/bin/env python3
"""A table and a tree of a macOS program are used by mouse and keyboard:
selecting, sorting, editing, check marks, opening and closing."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/tables")
from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from qmp_mouse import pointer

cli = parser()
cli.add_argument("--base", type=Path, default=ROOT / "current")
cli.add_argument("--host", type=Path, required=True, help="mxe-host executable")
cli.add_argument("--command", type=Path, required=True, help="mxe command of anyOS")
cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
cli.add_argument("--root", type=Path, required=True, help="libraries built by system/mxe/libraries.py")
cli.add_argument("--tests", type=Path, required=True, help="programs built from tests/mxe")
args = cli.parse_args()
base = args.base.resolve(strict=True)
args.output = args.output.resolve()
args.output.mkdir(parents=True)
disk = args.output / "test.qcow2"
overlay(base, disk, [
    (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"),
    *([(args.anyui.resolve(strict=True), "/Libraries/libanyui.so")] if args.anyui else []),
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("table",)),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/table window")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=540x260[\s\S]*tables ready", 30)
    time.sleep(1.5)
    guest.screenshot("start")
    with pointer(guest, q) as mouse:
        # The window is in the middle of the screen, its title above.
        def at(x, y, *more):
            mouse((242 + x, 209 + y), "left-down", "left-up", *more)

        def expect(text):
            guest.wait(text, 5)

        at(60, 52)
        expect(rb"selected 0 of 1")
        guest.key("down")
        expect(rb"selected 1 of 1")
        at(60, 24)
        expect(rb"first Anton")
        at(60, 24)
        expect(rb"first Row 30")
        at(170, 24)
        expect(rb"first Anton")
        guest.screenshot("sorted")
        at(222, 52)
        expect(rb"set on of 0 to 1")
        at(60, 52, "left-down", "left-up")
        time.sleep(.6)
        # The whole text is selected at first. German keyboard: two umlauts,
        # over the second one, the first one away.
        for k in ("end", "bracket_left", "semicolon", "left", "backspace", "x", "ret"):
            guest.key(k)
        expect("set name of 0 to Antonxö".encode())
        at(170, 72, "left-down", "left-up")
        expect(rb"open 1")
        at(362, 20)
        expect(rb"expanded Documents")
        time.sleep(.5)
        guest.screenshot("open")
        at(420, 40)
        expect(rb"item Letter")
        guest.key("down")
        expect(rb"item Old")
        guest.key("right")
        expect(rb"expanded Old")
        guest.key("left")
        expect(rb"collapsed Old")
        guest.screenshot("end")
    print("PASS selecting, sorting, editing, check marks, tree", flush=True)
