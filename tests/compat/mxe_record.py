#!/usr/bin/env python3
"""A macOS program records. The microphone of the machine is a file with a tone,
no device of the host is used. anyOS asks each time, except when a
program opens the microphone again at once. The test allows two recordings with
the mouse and refuses the last one."""
import os
from pathlib import Path

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "MXE/recording")
from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from synthetic_microphone import answer, microphone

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

args.adjust_qemu = lambda command: command + microphone(args.output / "sound")

q = str(args.output / "q")
with boot(args, disk, fresh=True, qmp=q, cpus=4, online=False, standard_user=True) as guest:
    guest.open_terminal()
    with pointer(guest, q) as mouse:
        if args.arm64:
            guest.enter("export MXE_ARCH=arm64")
        run = "mxe run /Users/Shared/mxe/record"
        guest.enter(run)
        for name in ("unit", "device"):
            answer(guest, mouse, args.output, name)
        guest.wait(rb"record: [1-9]\d checks, 0 failures", 40)
        guest.enter(run + " 8")
        answer(guest, mouse, args.output, "refused", allow=False)
        guest.wait(rb"record: silence, \d+ checks, 0 failures", 40)
print("PASS recording with the consent of the user, silence without it", flush=True)
