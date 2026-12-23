#!/usr/bin/env python3
"""A macOS program opens a window with controls of the desktop. Mouse and
keyboard use them, and the program hears of it."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/window")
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
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("window", "abi-chained")),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/abi-chained")
    guest.wait(rb"141 checks, 0 failures", 40)
    guest.enter("mxe run /Users/Shared/mxe/window")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=420x260", 12)
    time.sleep(1.5)
    guest.screenshot("window")
    with pointer(guest, q) as mouse:
        def at(x, y):
            mouse((302 + x, 280 + y), "left-down", "left-up")

        at(200, 40)
        guest.wait(rb"event 2 window 2: 1 ", 4)
        at(75, 225)
        guest.wait(rb"event 11 window 3: 1 ", 4)
        at(30, 112)
        guest.wait(rb"event 11 window 4: 2 1 ", 4)
        at(120, 155)
        for k in "abc":
            guest.key(k)
        guest.wait(rb"event 11 window 5: 2 .*abc", 4)
        at(350, 112)
        guest.wait(rb"event 11 window 6: 2 ", 4)
        guest.screenshot("clicked")
    print("PASS window, picture, button, check box, text field, slider", flush=True)
