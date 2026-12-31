# SPDX-License-Identifier: MIT
"""Private kernel overlays and retained serial logs for removable FAT tests."""
import json
from pathlib import Path
import subprocess
import tempfile

from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from run import check


def kernel_disk(image, kernel, work):
    image = image.resolve(strict=True)
    check(image.name == DISK, "provide the published clean system image")
    base = image.parent
    manifest = json.loads((base / "manifest.json").read_text())
    check(manifest["flavor"] == "clean", "a clean baseline is required")
    print("Baseline", manifest["commit"], flush=True)
    disk, flat = work / "vm.qcow2", work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", kernel, flat], check=True)
    overlay(base, disk, [(flat, "/System/kernel.bin")])
    inject_esp_kernel(image, disk, flat)
    return disk


def retain_log(work, output, prefix):
    # serial_log opens this file in place. Keep the fresh inode even if boot
    # fails, without replacing an earlier run's evidence.
    log = work / "verify.log"
    log.touch(exist_ok=False)
    saved = output / log.name
    try:
        saved.hardlink_to(log)
    except FileExistsError:
        saved = Path(tempfile.mkdtemp(prefix=prefix, dir=output)) / log.name
        saved.hardlink_to(log)
    print("Guest log", saved, flush=True)
    return log
