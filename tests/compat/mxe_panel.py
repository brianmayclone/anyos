#!/usr/bin/env python3
"""A macOS program opens the file dialogs of anyOS."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/files")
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
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("panel",)),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/panel window")
    guest.wait(rb"panels ready[\s\S]*first_present tid=\d+ win=\d+ size=420x120|first_present tid=\d+ win=\d+ size=420x120[\s\S]*panels ready", 30)
    time.sleep(1.5)
    with pointer(guest, q) as mouse:
        left, top = args.origin

        def press(x):
            mouse((left + x, top + 90), "left-down", "left-up")
            time.sleep(1.5)

        def expect(text):
            guest.wait(text.encode(), 6)

        # Only pictures and folders are shown: the folder "in", then two files.
        press(60)
        guest.screenshot("open")
        for k in ("home", "down", "shift-down", "ret"):
            guest.key(k)
        expect("open 1: a.png b.PNG.")
        press(60)
        guest.key("esc")
        expect("open 0: .")
        press(160)
        guest.screenshot("folder")
        guest.key("ret")
        expect("folder 1: in.")
        # The name has no extension, and the file is there already.
        press(260)
        guest.key("ret")
        time.sleep(.5)
        guest.screenshot("replace")
        check(b"save 1" not in guest.log.read_bytes(), "a file would be replaced without a question")
        guest.key("ret")
        expect("save 1: a.png.")
        press(260)
        guest.key("n")
        guest.key("ret")
        expect("save 1: n.png.")
        # The program closes this one, and goes on while it is open.
        press(360)
        guest.screenshot("closed")
        expect("closed by the program after")
        expect("sheet 0: .")
        press(60)
        guest.key("esc")
        expect("open 0: .")
    print("PASS opening, several files, folders, replacing, saving, closing", flush=True)
