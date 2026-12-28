#!/usr/bin/env python3
"""Starts of an image with AMD's driver, on the modelled Radeon of amd_gpu.py.

    python3 tests/drivers/amd_start.py --build build --sysroot SYSROOT --module build/amdgpu/amdgpu.mod --output build/amd-start

The usual start must leave the card alone. The entry of the start menu, which
the boot loader has to offer, brings the desktop to the card (amd). The file as
it is in a release does not find all parts of a real card here (amd-release):
the desktop has to start anyway, and the next usual start as well. SYSROOT is
changed: use a copy.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

import amd_boot
import amd_tables
import intel_boot

DESKTOP = r"[\s\S]*Userspace started"
CHECKS = [("normal", "Userspace started", False),
          ("amd", r"gpu=amdgpu[\s\S]*Desktop on (?!Intel)[^\n]*driver" + DESKTOP, True),
          ("amd-release", "gpu=amdgpu" + DESKTOP, False),
          ("normal-after", "Userspace started", False)]


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--build", type=Path, required=True)
    p.add_argument("--sysroot", type=Path, required=True)
    p.add_argument("--module", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    p.add_argument("--limit", type=float, default=100, help="seconds for each start")
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/AMD start")
    options = argparse.Namespace(output=args.output, limit=args.limit, ovmf=args.ovmf, module=None, id=None)
    drivers = args.sysroot / "System/Drivers"
    module, firmware = drivers / "modules/amdgpu.mod", drivers / "firmware/amdgpu"
    module.parent.mkdir(parents=True, exist_ok=True)
    firmware.mkdir(parents=True, exist_ok=True)
    image, good, prepared = args.output / "disk.img", True, None
    with tempfile.TemporaryDirectory(prefix="anyos-amd-") as work:
        kept = {name: firmware / f"sienna_cichlid_{name}.bin" for name in ("dmcub", "sdma")}
        for name, path in kept.items():
            if path.exists():
                shutil.copy(path, Path(work) / name)
        for name, expect, fitted in CHECKS:
            if prepared != fitted:
                prepared = fitted
                if fitted:
                    amd_boot.prepare(args.module, module)
                    kept["dmcub"].write_bytes(amd_tables.display_firmware())
                    kept["sdma"].write_bytes(amd_tables.copy_firmware())
                else:
                    shutil.copy(args.module, module)
                    for part, path in kept.items():
                        if (Path(work) / part).exists():
                            shutil.copy(Path(work) / part, path)
                subprocess.run([args.build / "buildsystem/mkimage", "--uefi", "--bootloader", args.build / "bootx64.efi",
                                "--kernel", args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf", "--output", image,
                                "--image-size", "4096", "--sysroot", args.sysroot, "--reset"],
                               check=True, stdout=subprocess.DEVNULL)
            ok = intel_boot.run(options, Path(work), image, name, expect, card="amd_gpu.py")
            log = (args.output / f"{name}.log").read_text(errors="replace")
            if name.startswith("normal") and re.search("Module amdgpu|gpu=amdgpu", log):
                print("         the usual start touched the driver")
                ok = False
            if name == "amd" and "picture: 1920x1080" not in (args.output / f"{name}-model.log").read_text():
                print("         no picture from the card")
                ok = False
            good &= ok
    image.unlink(missing_ok=True)
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
