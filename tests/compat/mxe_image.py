#!/usr/bin/env python3
"""Pictures of a macOS program: views, buttons, segments and table cells, and
the buttons are pressed."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/images")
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
cli.add_argument("--origin", type=int, nargs=2, default=(80, 358), help="upper left corner of the contents on the screen")
args = cli.parse_args()
base = args.base.resolve(strict=True)
args.output = args.output.resolve()
args.output.mkdir(parents=True)
disk = args.output / "test.qcow2"
overlay(base, disk, [
    (args.host.resolve(strict=True), "/System/mxe/bin/mxe-host"), (args.command.resolve(strict=True), "/System/bin/mxe"),
    *([(args.anyui.resolve(strict=True), "/Libraries/libanyui.so")] if args.anyui else []),
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("image",)),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/image window")
    guest.wait(rb"images ready[\s\S]*first_present tid=\d+ win=\d+ size=420x330|first_present tid=\d+ win=\d+ size=420x330[\s\S]*images ready", 30)
    time.sleep(1.5)
    guest.screenshot("start")
    with pointer(guest, q) as mouse:
        left, top = args.origin

        def at(x, y, text):
            mouse((left + x, top + y), "left-down", "left-up")
            guest.wait(text, 5)

        at(40, 96, rb"add")
        at(120, 96, rb"add")
        at(200, 96, rb"hold 1")
        at(244, 96, rb"hold 1")
        guest.screenshot("held")
        at(200, 96, rb"hold 0")
        at(353, 96, rb"with\b")
        at(140, 136, rb"part 1")
        at(353, 136, rb"reloaded")
        time.sleep(.5)
        guest.screenshot("changed")
        at(353, 96, rb"without")
        # 9000 rows now, about 600 KB in one message. The connection must survive.
        at(353, 136, rb"reloaded")
        time.sleep(1.5)
        at(220, 136, rb"part 2")
        guest.screenshot("end")
    print("PASS pictures in buttons, segments and tables", flush=True)
