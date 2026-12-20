#!/usr/bin/env python3
"""Exercise Linux signalfd semantics on the host and both LXE ABIs."""
import argparse
import fcntl
from pathlib import Path
import json
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from common_base import DISK, ROOT, overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot
from compat.run import check, guest_diagnostics


def binaries(opt):
    opt.mkdir(parents=True, exist_ok=True)
    for bits, flags, name in [(32, [], "sig32"), (64, [], "sig64"),
                              (64, ["-DLXE_NAMESPACE"], "signs")]:
        subprocess.run(["cc", f"-m{bits}", *flags, "-O2", "-Wall", "-Wextra", "-Werror",
                        "-ffreestanding", "-fno-stack-protector", "-fno-pie", "-no-pie",
                        "-fomit-frame-pointer", "-mstackrealign", "-nostdlib", "-static",
                        HERE / "signalfd.c", "-o", opt / name], check=True)



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=Path("build"))
    parser.add_argument("--output", type=Path, default=Path("build/compat-signalfd"))
    parser.add_argument("--kernel", type=Path)
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    kernel = args.kernel or args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf"
    with tempfile.TemporaryDirectory(dir=output) as work:
        base = (ROOT / "current").resolve(strict=True)
        print("Base", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
        opt = Path(work) / "opt"
        binaries(opt)
        for bits in (64, 32):
            result = subprocess.run([opt / f"sig{bits}"], timeout=8, capture_output=True)
            check(result.returncode == 0 and b"SIGNALFD_OK" in result.stdout,
                  f"Linux {bits}-bit reference failed: {result.stdout!r}")
            print(f"PASS Linux {bits}-bit signalfd", flush=True)
        disk = Path(work) / "guest.qcow2"
        flat = Path(work) / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", kernel, flat], check=True)
        overlay(base, disk, [(flat, "/System/kernel.bin")] + [
            (f, "/System/var/lxe/rootfs/opt/" + f.name) for f in opt.iterdir()])
        inject_esp_kernel(base / DISK, disk, flat)
        with (args.build / ".guest-verify.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            with boot(args, disk, fresh=True) as guest:
                for bits in (64, 32):
                    result = guest.command(f"lxe run /opt/sig{bits}", timeout=24)
                    check(b"SIGNALFD_OK" in result, f"LXE {bits}-bit failure in {output}")
                    print(f"PASS LXE {bits}-bit signalfd", flush=True)
                ns = guest.command("lxe run --user /opt/signs", timeout=24)
                check(b"SIGNALFD_NAMESPACE_OK" in ns, f"namespace failure in {output}")
                print("PASS LXE signalfd in sealed user, PID and mount namespaces", flush=True)
                errors = guest_diagnostics((output / "verify.log").read_bytes())
                check(not errors, f"guest errors {errors}")


if __name__ == "__main__":
    main()
