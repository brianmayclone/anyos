#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Unplug during a FAT16 copy and test a different stick on the same xHCI port.

    python3 tests/drivers/usb_unplug_vm.py --build build/common-base/clean \
        --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf --output build/usb-unplug

Only the two synthetic sticks outlive the guest long enough for host checks.
If verify.log already exists, the new log goes in a fresh usb-unplug-* directory.
"""
from copy import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from usb_unplug import (REGISTER, SECTORS, check_replacement, interrupt_copy, media,
                        monitor, mounted_disk, replacement_complete)

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
from common_base import DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check, guest_diagnostics


def drives(old, new):
    # Only the disposable media need writes visible outside QEMU. Slow down
    # the first copy to allow observation before completion on a busy host.
    options = []
    for image, name in ((old, "first"), (new, "second")):
        path = str(image.resolve(strict=True)).replace(",", ",,")
        drive = f"if=none,id={name},format=raw,file={path},snapshot=off"
        if name == "first":
            drive += ",throttling.bps-write=524288"
        options.extend(["-drive", drive])
    return options


def exercise(guest, old):
    def attach(name, drive):
        start = guest.offset = guest.log.stat().st_size
        monitor(guest, f"device_add usb-storage,id={name},drive={drive},bus=usbx.0,port=1,removable=on")
        guest.wait(REGISTER, 30)
        return mounted_disk(guest.log.read_bytes()[start:])

    disk = attach("old", "first")
    reported = interrupt_copy(guest, old, disk)
    print(f"dd reported {reported}/{SECTORS * 512} bytes, partial payload on old medium", flush=True)
    replacement = attach("new", "second")
    folder = f"/Volumes/disk{replacement}"
    output = guest.command(f"dd if={folder}/SOURCE.BIN of={folder}/COPY.BIN bs=64k conv=fsync")
    check(replacement_complete(output, guest.done), "replacement copy failed")
    guest.command("sync")
    print(f"Removed disk {disk}, copied on replacement disk {replacement}", flush=True)


def run_guest(args, disk, old, new):
    # The private system overlay is already disposable. Avoid a global
    # -snapshot so the host can observe writes to the two raw sticks.
    run = copy(args)
    run.output = disk.parent
    run.persistent_overlay = True
    run.usb_hotplug = True
    extra = ["-fw_cfg", "name=opt/org.anyos/verbose,string=1"] + drives(old, new)
    run.adjust_qemu = lambda cmd: cmd + extra
    # serial_log opens this file in place. Link the fresh inode before boot
    # so even an interrupted run keeps its output without replacing old logs.
    log = run.output / "verify.log"
    log.touch(exist_ok=False)
    saved = args.output / log.name
    try:
        saved.hardlink_to(log)
    except FileExistsError:
        saved = Path(tempfile.mkdtemp(prefix="usb-unplug-", dir=args.output)) / log.name
        saved.hardlink_to(log)
    print("Guest log", saved, flush=True)
    with boot(run, disk, fresh=True, cpus=2) as guest:
        exercise(guest, old)
    errors = guest_diagnostics(log.read_bytes())
    check(not errors, f"guest diagnostics: {errors}")


def main():
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    if not args.kernel or args.image or args.host_gpu:
        cli.error("provide --kernel with a clean baseline and standard graphics")
    base = args.build.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    check(manifest["flavor"] == "clean", "a clean baseline is required")
    print("Baseline", manifest["commit"], flush=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Drivers/USB storage removal during copy")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with media() as (old, new), tempfile.TemporaryDirectory(dir=args.output) as work:
        disk, flat = Path(work) / "vm.qcow2", Path(work) / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        overlay(base, disk, [(flat, "/System/kernel.bin")])
        inject_esp_kernel(base / DISK, disk, flat)
        run_guest(args, disk, old, new)
        check_replacement(new)
    print("PASS USB removal during partial copy and intact replacement")


if __name__ == "__main__":
    main()
