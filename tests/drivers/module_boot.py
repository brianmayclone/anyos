#!/usr/bin/env python3
"""Load kernel modules in a small anyOS guest (Linux/KVM, OVMF).

The image holds the kernel, the given modules and their list, no user space.
Without --module the service test in module_services.c is built and used.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/compat"))
import vm_preview
from vm_process import vm_process

FLAGS = ["--target=x86_64-unknown-none", "-std=c11", "-O2", "-ffreestanding", "-fno-pic",
         "-mno-red-zone", "-mgeneral-regs-only", "-mcmodel=kernel", "-fno-stack-protector",
         "-Wall", "-Wextra", "-Werror"]


def service_test(work):
    source = ROOT / "tests/drivers/module_services.c"
    unlinked, module = work / "services.o", work / "services.mod"
    subprocess.run(["clang", *FLAGS, "-I", ROOT / "drivers/module/include",
                    "-c", source, "-o", unlinked], check=True)
    subprocess.run(["ld", "-r", "-d", unlinked, "-o", module], check=True)
    return module


def build_image(work, build, modules, files):
    sysroot = work / "sysroot"
    store = sysroot / "System/Drivers/modules"
    store.mkdir(parents=True)
    (sysroot / "System/etc").mkdir()
    for module in modules:
        (store / (module.stem + ".mod")).write_bytes(module.read_bytes())
    names = "".join(module.stem + "\n" for module in modules)
    (sysroot / "System/etc/modules.conf").write_text("# test\n" + names)
    for item in files:
        source, _, target = item.partition("=")
        target = sysroot / target.lstrip("/")
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(Path(source).read_bytes())
    used = sum(p.stat().st_size for p in sysroot.rglob("*") if p.is_file()) >> 20
    image = work / "anyos.img"
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader", build / "bootx64.efi",
                    "--kernel", build / "kernel/x86_64-anyos/release/anyos_kernel.elf",
                    "--output", image, "--sysroot", sysroot,
                    "--image-size", str(192 + 2 * used), "--reset"],
                   check=True, stdout=subprocess.DEVNULL)
    return image


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--module", type=Path, action="append", default=[])
    parser.add_argument("--file", action="append", default=[], metavar="SOURCE=TARGET")
    parser.add_argument("--device", action="append", default=[], help="Extra QEMU device")
    parser.add_argument("--memory", type=int, default=2048, help="MiB")
    parser.add_argument("--expect", default="MODTEST PASS", help="Regular expression for success")
    parser.add_argument("--timeout", type=int, default=50)
    parser.add_argument("--log", type=Path, required=True)
    args = parser.parse_args()
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/Kernel module")
    args.log.parent.mkdir(parents=True, exist_ok=True)
    args.log.write_bytes(b"")
    with tempfile.TemporaryDirectory(prefix="anyos-module-") as work:
        work = Path(work)
        modules = args.module or [service_test(work)]
        image = build_image(work, args.build, modules, args.file)
        command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4",
                   "-m", str(args.memory), "-machine", "q35", "-display", "none", "-vga", "std",
                   "-nic", "none", "-no-reboot", "-serial", f"file:{args.log.resolve()}",
                   "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                   "-drive", f"if=none,id=os,format=raw,file={image}",
                   "-device", "ide-hd,drive=os,bus=ide.0"]
        for device in args.device:
            command += ["-device", device]
        attach = vm_preview.standalone_monitor(command)
        start = time.monotonic()
        with vm_process(command) as vm:
            attach(vm, args.log)
            result = "timeout"
            while time.monotonic() - start < args.timeout:
                text = args.log.read_text(errors="replace")
                if re.search(args.expect, text):
                    result = "PASS"
                elif re.search("KERNEL PANIC|MODTEST FAIL|Module [a-z0-9-]+: ", text):
                    result = "FAIL"
                elif vm.poll() is not None:
                    result = "guest stopped"
                else:
                    time.sleep(.2)
                    continue
                time.sleep(.5)
                break
    print(f"{result} after {time.monotonic() - start:.0f} s, log {args.log}")
    if result != "PASS":
        lines = [l for l in args.log.read_text(errors="replace").splitlines() if l.strip()]
        print("\n".join(lines[-40:]))
        raise SystemExit(1)


if __name__ == "__main__":
    main()
