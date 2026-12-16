#!/usr/bin/env python3
"""Compare CPU and RV100 commands in a disposable anyOS compositor process."""
import argparse
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


def image(tmp, kernel, log):
    fs = tmp / "sysroot"
    shutil.copytree(ROOT / "build/sysroot", fs, symlinks=True)
    (fs / "boot").mkdir(exist_ok=True)
    config = (ROOT / "sysroot/boot/boot.cfg").read_text()
    config = re.sub(r"^timeout=.*$", "timeout=1", config, flags=re.MULTILINE)
    (fs / "boot/boot.cfg").write_text(config.replace("default=0", "default=1"))
    obj = tmp / "blit.o"
    disk = tmp / "blit.img"
    comp = fs / "System/compositor/compositor"
    comp.unlink(missing_ok=True)
    subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                    "-mno-red-zone", "-I", ROOT / "include", "-c", Path(__file__).with_suffix(".c"),
                    "-o", obj], check=True)
    subprocess.run(["ld.lld", "-T", ROOT / "libs/stdlib/link.ld", "--oformat=binary",
                    obj, "-o", comp], check=True)
    subprocess.run(["build/buildsystem/mkimage", "--stage1", "build/stage1.bin",
                    "--stage2", "build/stage2.bin", "--kernel", kernel, "--output", disk,
                    "--image-size", "4096", "--sysroot", fs, "--fs-start", "128",
                    "--boot-cfg", fs / "boot/boot.cfg", "--boot-logo", "kernel/src/graphics/boot_logo.bin",
                    "--boot-font", "build/boot_font.bin"], check=True, cwd=ROOT, stdout=log)
    return disk


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--kernel", type=Path,
                        default=ROOT / "build/kernel/x86_64-anyos/release/anyos_kernel.elf")
    parser.add_argument("--output", type=Path, default=ROOT / "build/amd-blit")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    serial = args.output.resolve() / "rv100.serial"
    with tempfile.TemporaryDirectory() as work, (args.output / "test.log").open("w") as log:
        disk = image(Path(work), args.kernel.resolve(strict=True), log)
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048",
               "-nic", "none", "-display", "none", "-vga", "none", "-device", "ati-vga,model=rv100",
               "-drive", f"if=none,id=os,format=raw,snapshot=on,file={disk}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
               "-serial", f"file:{serial}", "-no-reboot"]
        serial.write_bytes(b"")
        with subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT) as proc:
            try:
                deadline = time.monotonic() + 40
                while time.monotonic() < deadline and proc.poll() is None:
                    data = serial.read_bytes()
                    if b"AMD_BLIT_PASS pixels=786432" in data:
                        samples = re.findall(rb"AMD_BLT op=[23] width=\d+ cpu_tsc=\d+ "
                                             rb"device_tsc=\d+ ram_tsc=\d+", data)
                        if len(samples) != 6 or b"WC, 2D copy/fill" not in data:
                            raise RuntimeError(f"incomplete metrics in {serial}")
                        for sample in samples:
                            print(sample.decode())
                        print("PASS 786432 matching pixels on QEMU RV100")
                        return
                    if re.search(rb"AMD_BLIT_FAILED|KERNEL PANIC|EXCEPTION:|Crash Report", data):
                        break
                    time.sleep(.15)
                raise RuntimeError(f"failed, see {serial}")
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait(timeout=10)


if __name__ == "__main__":
    main()
