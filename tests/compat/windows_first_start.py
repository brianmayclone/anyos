#!/usr/bin/env python3
"""The first start of a Windows program on a new system, and one after a restart.

The published image has no folder of WXE yet. An ordinary user starts a program
that writes to the registry. After a restart the entries must still be there.
"""
import os
from pathlib import Path
import re
import subprocess

os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Office/Erster-Start")
from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject, inject_esp_kernel
from run import check

cli = parser()
cli.add_argument("--wxe", type=Path, help="wxe of the same state as the kernel")
cli.add_argument("--store", type=Path, required=True, help="output of build-pe-registry-store.sh")
args = cli.parse_args()
args.output = args.output.resolve()
args.persistent_overlay = True
base, disk = (ROOT / "current").resolve(strict=True), args.output / "test.qcow2"
changed = [(args.store.resolve(strict=True), "/System/bin/rs.exe")]
if args.wxe:
    changed.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
if args.kernel:
    changed.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
args.output.mkdir(parents=True)
if args.image:
    # A kernel only runs with the desktop of its own state, so prefer the image of a build.
    check(not args.kernel and not args.wxe, "--image already has a kernel and wxe")
    image = args.image.resolve(strict=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", image, disk], check=True)
    inject(image, disk, changed)
else:
    overlay(base, disk, changed)
if args.kernel:
    inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve(strict=True))

# "check" removes the entries when it has found them.
for start, steps in enumerate((("write", "check", "write"), ("check", "write", "check"))):
    with boot(args, disk, fresh=start == 0, online=False, standard_user=True) as guest:
        # That can be before or after the sign-in.
        guest.offset = 0
        done = guest.wait(rb"wxe: (offline runtime ready|automatic setup deferred)", 120)
        check(b"automatic setup deferred" not in done, "WXE could not set itself up")
        guest.open_terminal()
        for step in steps:
            guest.offset = guest.log.stat().st_size
            guest.enter("wxe run /System/bin/rs.exe " + step)
            out = guest.wait(guest.done.replace(b"code=0 ", rb"code=(\d+) "), 120)
            check(re.search(rb"wxe run: process \d+ exited with 0\b", out), f"start {start + 1}: '{step}' failed")
        guest.screenshot(f"start{start + 1}")
        guest.command("sync")
    guest.log.rename(guest.log.with_name(f"start{start + 1}.log"))
print("PASS first start of a Windows program on a new system, and after a restart", flush=True)
