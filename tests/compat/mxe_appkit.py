#!/usr/bin/env python3
"""A small AppKit application is used by mouse and keyboard: controls, menu
shortcuts, a message, resizing and closing."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/AppKit")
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
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("appkit",)),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/appkit")
    guest.wait(rb"\d+ checks, 0 failures", 40)
    time.sleep(1)  # until the shell reads keys again
    guest.enter("mxe run /Users/Shared/mxe/appkit window")
    guest.wait(rb"demo ready", 15)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=460x300", 12)
    time.sleep(1.5)
    guest.screenshot("start")
    with pointer(guest, q) as mouse:
        def at(x, y):
            mouse((282 + x, 189 + y), "left-down", "left-up")

        def expect(text):
            guest.wait(text, 5)

        at(100, 50)
        expect(rb"area down (79|80|81) (69|70|71) clicks 1")
        at(100, 155)
        for k in "abc":
            guest.key(k)
        expect(rb"text abc")
        guest.key("ret")
        expect(rb"entered abc")
        at(250, 155)
        expect(rb"check 1")
        at(120, 198)
        expect(rb"slide [4-6]\.")
        at(390, 265)
        expect(rb"greet Hello abc")
        at(390, 155)
        time.sleep(.6)
        guest.screenshot("list")
        guest.key("down")
        guest.key("ret")
        expect(rb"pick Two")
        guest.key("ctrl-m")
        expect(rb"mark")
        mouse((238, 12), "left-down", "left-up")
        time.sleep(.6)
        guest.screenshot("menu")
        mouse((262, 42), "left-down", "left-up")
        expect(rb"mark")
        at(280, 265)
        time.sleep(1.2)
        guest.screenshot("message")
        guest.key("ret")
        expect(rb"answer 1000")
        guest.key("ctrl-k")
        time.sleep(1)
        guest.key("esc")
        expect(rb"answer 1001")
        mouse((740, 487), "left-down", (780, 510), (800, 527), "left-up")
        expect(rb"size 5[12]\d 3[56]\d area 4[78]\d")
        time.sleep(1)
        guest.screenshot("larger")
        mouse((296, 175), "left-down", "left-up")
        expect(rb"should close")
        expect(rb"goodbye")
        time.sleep(.6)
        guest.screenshot("end")
    print("PASS drawing, controls, menu, message, resizing, closing", flush=True)
