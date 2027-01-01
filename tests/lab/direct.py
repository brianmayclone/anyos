#!/usr/bin/env python3
"""An image that starts a graphics module by itself on a computer without
keyboard and monitor, see "Direct start" in docs/hardware-lab.md.

    python3 tests/lab/direct.py --output DIR [--driver i915] [--screen HDMI-A-1]
    python3 tests/drivers/no_monitor.py --image DIR/anyos-bios.qcow2 --bios --output build/no-monitor

DIR gets one image for computers that start by BIOS, one for UEFI, and a
manifest. It is the system from build/sysroot with the accounts of a release: only
root, without a password, so set one before the computer is on a network. Left out:
Android, macOS, speech models and test programs, they only make the transfer
longer. The driver writes much more than usual into System/logs/system.log.

With --programs ROOT, a directory from linux_root.py, the Linux programs of
graphics.py run by themselves after the start: buffers of the card, then a picture
drawn by Mesa's own driver. ROOT takes the place of the Linux programs of anyOS.
They only test the driver, anyOS has no 3D of its own from that. Their results are in
System/var/lxe/rootfs/graphics-test.log on the disk, the last line is CLIENT PASS or FAIL.

These images are for tests and never for others: they skip the start menu.
"""
import argparse
import json
import mmap
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from graphics import BUFFERS, LIMIT, ROOT, commit, i915_chip, programs
from module_boot import linux_program

LEFT_OUT = ("System/axe", "System/mxe", "System/Library/Models", "System/var/lxe/rootfs/opt",
            "System/Drivers/modules", "System/Drivers/firmware/amdgpu", "System/users", "Users")
TITLES = {"i915": ("anyOS (Intel 3D driver test)", "bootlog gpu=i915"), "amdgpu": ("anyOS (AMD 3D driver test)", "bootlog gpu=amdgpu")}


def loader(work, build, params, module):
    """The UEFI loader, built beside the normal one"""
    target = build / "uefi-direct"
    env = os.environ | {"RUSTFLAGS": "-Awarnings", "ANYOS_DRIVER_MODULES": f"{module};", "ANYOS_START_ENTRY": params}
    subprocess.run(["cargo", "build", "--release", "--quiet", "--manifest-path", ROOT / "bootloader/uefi/Cargo.toml",
                    "--target-dir", target, "--target", "x86_64-unknown-uefi", "-Zbuild-std=core,alloc",
                    "-Zbuild-std-features=compiler-builtins-mem"], cwd=ROOT, env=env, check=True)
    return shutil.copy(target / "x86_64-unknown-uefi/release/anyos-uefi-boot.efi", work / "bootx64.efi")


def add_programs(root, linux, driver, chip):
    """The tests run by themselves once the card is ready. Only known services
    are started, so they take the place of one that no test needs."""
    rootfs = root / "System/var/lxe/rootfs"
    shutil.rmtree(rootfs, ignore_errors=True)
    shutil.copytree(linux, rootfs, symlinks=True)
    linux_program(ROOT / "tests/drivers" / BUFFERS[driver], rootfs / "usr/bin/buffers")
    linux_program(ROOT / "tests/drivers/run_client.c", root / "System/bin/client")
    service = root / "System/bin/contactsd"
    service.unlink()  # a hard link into build/sysroot
    subprocess.run(["clang", "--target=x86_64-unknown-none", "-nostdlib", "-static", "-fuse-ld=bfd",
                    "-Wl,-Ttext-segment=0x08000000,-z,noexecstack,--build-id=none", "-DLINUX", "-DQUIET",
                    ROOT / "tests/drivers/idle.S", "-o", service], check=True)
    (rootfs / "commands").write_text("\n".join(["output /graphics-test.log", "/dev/dri/renderD128", LIMIT, "/usr/bin/buffers", *programs(chip)]) + "\n")


def hide_builder(raw):
    """Programs contain the paths of their sources for error messages. The name
    in the path of the home folder becomes as many x, in the finished image, so
    that nothing is missed. A release is built in a neutral folder instead."""
    home = os.fsencode(Path.home()) + b"/"
    name = os.path.basename(home[:-1])
    neutral, count, at = home.replace(name, b"x" * len(name)), 0, 0
    with raw.open("r+b") as file, mmap.mmap(file.fileno(), 0) as data:
        while (at := data.find(home, at)) >= 0:
            data[at : at + len(home)] = neutral
            count += 1
        data.flush()
        if data.find(home) >= 0:
            raise RuntimeError("the image still contains private paths")
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--driver", choices=TITLES, default="i915")
    parser.add_argument("--screen", default="memory", help="use this connector although no monitor answers there, such as HDMI-A-1")
    parser.add_argument("--programs", type=Path, metavar="ROOT", help="run the 3D tests, ROOT comes from linux_root.py")
    parser.add_argument("--i915-chip", type=i915_chip, help="require this Intel chip on the EGL render node")
    parser.add_argument("--quiet", action="store_true", help="the driver writes no more than usual")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.i915_chip and (args.driver != "i915" or not args.programs):
        parser.error("--i915-chip requires --programs and i915")
    build, out = args.build.resolve(), args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    title, params = TITLES[args.driver]
    module = build / f"amdgpu/{args.driver}.mod"
    with tempfile.TemporaryDirectory(prefix="direct-", dir=build) as work:
        work = Path(work)
        root = work / "sysroot"
        # Hard links: nothing is copied, and nothing in build/sysroot changes.
        left_out = {build / "sysroot" / name for name in LEFT_OUT}
        shutil.copytree(build / "sysroot", root, symlinks=True, copy_function=os.link,
                        ignore=lambda folder, names: [n for n in names if Path(folder, n) in left_out])
        (root / "System/users/perm").mkdir(parents=True)
        (root / "Users/Shared").mkdir(parents=True)
        subprocess.run(["cmake", f"-DUSERS_CONF={ROOT}/config/release-users.conf", f"-DCONFIG_DIR={ROOT}/config",
                        f"-DSYSROOT_DIR={root}", "-P", ROOT / "config/provision_users.cmake"], check=True, capture_output=True)
        modules, settings = root / "System/Drivers/modules", root / "System/etc"
        modules.mkdir(parents=True)
        shutil.copy(module, modules)
        shutil.copy(module.with_suffix(".licences.txt"), modules)
        for name, text in (("screen", args.screen), ("desktop", "1"), *(() if args.quiet else (("debug", "1"),))):
            (settings / f"linuxkpi-{name}").write_text(text)
        if args.programs:
            add_programs(root, args.programs, args.driver, args.i915_chip)
        (work / "boot.cfg").write_text(f"timeout=3\ndefault=0\n\n[{title}]\nkernel=0\nparams={params}\n")
        common = [build / "buildsystem/mkimage", "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                  "--image-size", "4096", "--sysroot", root, "--reset"]
        kinds = {"bios": ["--stage1", build / "stage1.bin", "--stage2", build / "stage2.bin", "--fs-start", "128",
                          "--boot-cfg", work / "boot.cfg", "--boot-logo", ROOT / "kernel/src/graphics/boot_logo.bin",
                          "--boot-font", build / "boot_font.bin"],
                 "uefi": ["--uefi", "--bootloader", loader(work, build, params, module.name)]}
        for kind, options in kinds.items():
            raw = work / f"{kind}.img"
            with (out / f"{kind}.log").open("w") as log:
                subprocess.run([*common, "--output", raw, *options], stdout=log, stderr=log, check=True)
            hidden = hide_builder(raw)
            image = out / f"anyos-{kind}.qcow2"
            subprocess.run(["qemu-img", "convert", "-c", "-W", "-O", "qcow2", raw, image], check=True)
            raw.unlink()
            print(image, image.stat().st_size >> 20, "MiB,", hidden, "paths made neutral")
    (out / "manifest.json").write_text(json.dumps({"commit": commit()}) + "\n")


if __name__ == "__main__":
    main()
