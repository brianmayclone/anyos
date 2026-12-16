#!/usr/bin/env python3
"""Exercise native user-process fault cleanup in a disposable, offline KVM guest."""
import argparse
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time

from run import Guest, HERE, check


def image(build, work):
    root = work / "root"
    shutil.copytree(build / "sysroot", root, symlinks=True)
    obj = work / "trap.o"
    subprocess.run(["clang", "-target", "x86_64-none-elf", "-O2", "-ffreestanding",
                    "-fno-stack-protector", "-fno-pie", "-mno-red-zone", "-c",
                    HERE / "fault_exit.c", "-o", obj], check=True)
    subprocess.run(["ld.lld", "-T", HERE.parents[1] / "libs/stdlib/link.ld",
                    "--oformat=binary", obj, "-o", root / "System/bin/traptest"], check=True)
    disk = work / "guest.img"
    subprocess.run([build / "buildsystem/mkimage", "--uefi", "--bootloader",
                    build / "bootx64.efi", "--kernel",
                    build / "kernel/x86_64-anyos/release/anyos_kernel.elf", "--output",
                    disk, "--image-size", "4096", "--sysroot", root],
                   check=True, stdout=subprocess.DEVNULL)
    return disk


def verify(guest, cycles):
    guest.login(False)
    pids = set()
    for _ in range(cycles):
        guest.enter("traptest")
        report = guest.wait(rb"--- End Crash Report ---", 12)
        match = re.search(rb"EXCEPTION: Invalid opcode .*?CS=0x2b .*?TID=(\d+)", report)
        check(match and b'"traptest"' in report, "expected user-space trap report")
        pids.add(match[1])
        guest.wait(rb"spawn: '/System/CrashDialog.app'", 10)
        guest.wait(rb"compositor: first_present tid=", 10)
        time.sleep(.5)
        guest.key("alt-f4")
        time.sleep(.5)
        check(b"x86_64 4 CPU(s)" in guest.command("/system/bin/uname -a", 12),
              "terminal did not recover")
    log = guest.log.read_bytes()
    check(len(pids) == cycles and log.count(b"EXCEPTION:") == cycles,
          "unexpected exception or incomplete run")
    check(not re.search(rb"SPIN TIMEOUT|KERNEL PANIC|skipped deferred|queue full", log),
          "unexpected kernel diagnostics")
    print(f"FAULT_EXIT_OK cycles={cycles}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", type=Path, default=HERE.parents[1] / "build")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--cycles", type=int, default=5)
    args = parser.parse_args()
    check(args.cycles > 0, "positive cycle count required")
    with tempfile.TemporaryDirectory(dir=args.build, prefix="fault-") as tmp:
        work = Path(tmp).resolve()
        disk = image(args.build.resolve(), work)
        monitor, log = work / "monitor", work / "guest.log"
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048M",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=disk,file={disk},format=raw,snapshot=on",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=disk,bus=ahci0.0",
               "-no-reboot", "-nic", "none", "-display", "none", "-vga", "std",
               "-serial", f"file:{log}", "-monitor", f"unix:{monitor},server=on,wait=off"]
        with subprocess.Popen(cmd) as proc, socket.socket(socket.AF_UNIX) as sock:
            try:
                for _ in range(100):
                    if monitor.exists():
                        break
                    time.sleep(.1)
                sock.settimeout(8)
                sock.connect(str(monitor))
                verify(Guest(proc, sock, log, False), args.cycles)
            except Exception:
                if log.exists():
                    print(log.read_bytes()[-2000:].decode(errors="replace"))
                raise
            finally:
                proc.terminate()
                try:
                    proc.wait(8)
                except subprocess.TimeoutExpired:
                    proc.kill()


if __name__ == "__main__":
    main()
