#!/usr/bin/env python3
"""A macOS program draws the controls of libanyui into a picture of its own."""
import os
from pathlib import Path
import subprocess
import time

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/cells")
from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel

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
    *((args.tests.resolve() / name, f"/Users/Shared/mxe/{name}") for name in ("cells",)),
    *((p.resolve(), f"/System/mxe/root/{p.relative_to(args.root)}") for p in sorted(args.root.rglob("*")) if p.is_file())])
if args.kernel:
    flat = args.output / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    inject_esp_kernel(base / DISK, disk, flat)
with boot(args, disk, fresh=True, cpus=2, online=False, standard_user=True) as guest:
    guest.open_terminal()
    guest.enter("mxe run /Users/Shared/mxe/cells show")
    guest.wait(rb"cells: \d+ checks, 0 failures", 30)
    time.sleep(3)
    guest.screenshot("cells")
print("PASS cells")
