#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Move the desktop to a Windows display driver and back while anyOS runs (Linux/KVM, OVMF).

    python3 tests/drivers/nt/live.py --package viogpudo/w11/amd64 --kernel KERNEL.elf --output DIR

The VM has one card, which shows the desktop with the driver of anyOS. The signed
package from virtio-win is installed, takes over, and is removed. Then a driver
of our own hangs while it starts, and the desktop has to come back. At last the
good driver starts by itself after a restart. No step restarts the desktop. The
package is not part of anyOS. A virtual card proves nothing about a real one.
"""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import time

from package import REPO, STORE
from setup_handover import programs
from run import Guest
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

ON = b"NT display: the desktop is on this card"
BACK = b"NT display: the desktop is back on"
AT = "00:08.0"
PROGRAMS = ("driverctl", "svc", "compositor", "devicemanager", "notifyd", "wxe")


def shown(guest, output, name):
    """The desktop answers and the monitor shows it: a command changes the picture."""
    def grab():
        path = output / f"{name}.ppm"
        path.unlink(missing_ok=True)
        guest.send(f'screendump "{path}"')
        for _ in range(20):
            if path.exists() and path.stat().st_size > 1 << 20:
                break
            time.sleep(.1)
        return path.read_bytes().split(b"\n", 3)[3]
    time.sleep(1)
    before = grab()
    guest.command("ls /System", 20)
    time.sleep(1)
    after = grab()
    points = len(before) // 3
    changed = sum(before[i:i + 3] != after[i:i + 3] for i in range(0, len(before), 3))
    lit = sum(any(after[i:i + 3]) for i in range(0, len(after), 3))
    guest.screenshot(name)
    linux_gui.check(points // 2 < lit and 200 < changed < points // 2,
                    f"{name}: {changed} of {points} points changed, {lit} are lit")
    print(f"PASS {name}: {changed} of {points} points follow the desktop", flush=True)


def start_program(work, anyelf):
    here = REPO / "tests/drivers/nt/live_start"
    subprocess.run(["cargo", "build", "--release", "--quiet", "--manifest-path", here / "Cargo.toml",
                    "--target", REPO / "x86_64-anyos-user.json", "--target-dir", REPO / "build/live-start",
                    "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem", "--config",
                    f"target.x86_64-anyos-user.rustflags=['-Clink-arg=-T{REPO}/libs/stdlib/link.ld','-Awarnings']"],
                   check=True, cwd=REPO)
    subprocess.run([anyelf, "bin", REPO / "build/live-start/x86_64-anyos-user/release/live_start.elf",
                    work / "live_start"], check=True)
    return work / "live_start"


def run(args, work):
    base = args.base.resolve(strict=True)
    anyelf = base / "buildsystem/anyelf"
    built = programs(work, anyelf, PROGRAMS)
    tool = start_program(work, anyelf)
    subprocess.run(["bash", REPO / "tests/drivers/nt/build.sh", work / "own"], check=True)
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    hang = work / "own/hang.sys"
    about = work / "driver.conf"
    about.write_text("service=Hang\nimage=hang.sys\nclass=display\nmatch=1AF4:1050\n")
    order = work / "order"
    order.write_text(f"{AT} 1af4:1050 1100:1af4 01 {hashlib.sha256(hang.read_bytes()).hexdigest()}\n")
    files = [(flat, "/System/kernel.bin"), (built["driverctl"], "/System/bin/driverctl"),
             (built["svc"], "/System/bin/svc"), (built["notifyd"], "/System/notifyd"),
             (built["wxe"], "/System/bin/wxe"), (tool, "/System/bin/live_start"),
             (built["compositor"], args.compositor),
             (built["devicemanager"], "/Applications/Device Manager.app/Device Manager"),
             (order, "/System/gfx/order"), (about, "/System/gfx/hang/driver.conf"), (hang, "/System/gfx/hang/hang.sys")]
    package = sorted(p for p in args.package.iterdir() if p.suffix != ".pdb")
    files += [(p, f"/System/gfx/good/{p.name}") for p in package]
    inf = next(p.name for p in package if p.suffix == ".inf")
    disk = args.output / "vm.qcow2"
    disk.unlink(missing_ok=True)
    overlay(base, disk, files)
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Live"
    os.environ["GUEST_SCREEN"] = "1024x768"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              persistent_overlay=True,
                              adjust_qemu=lambda c: [w + ",addr=8" if w.startswith("virtio-vga") else w for w in c])
    linux_gui.Guest = Guest
    log = args.output / "verify.log"

    def count(text):
        return log.read_bytes().count(text)

    with linux_gui.boot(boot, disk, fresh=True, cpus=2) as guest:
        shown(guest, args.output, "own-driver")
        out = guest.command(f"driverctl package-install {AT} /System/gfx/good/{inf}", 120, expected_status=0)
        linux_gui.check(b"in use" in out and b"not in use" not in out and count(ON) == 1, f"not taken over: {out!r}")
        print("PASS live on", flush=True)
        shown(guest, args.output, "live-on")
        time.sleep(12)
        works = guest.command("cat /System/Drivers/nt.attempts", 20)
        linux_gui.check(b" works" in works, f"not remembered as good: {works!r}")
        guest.command("cat /System/Drivers/nt.running", 20, expected_status=0)
        guest.command(f"driverctl package-remove {AT}", 60, expected_status=0)
        guest.command("cat /System/Drivers/nt.running", 20, expected_status=1)
        linux_gui.check(count(BACK) == 1, "the desktop did not come back")
        print("PASS live back", flush=True)
        shown(guest, args.output, "live-back")

        guest.command(f"mkdir {STORE}", 20)
        for name in ("driver.conf", "hang.sys"):
            guest.command(f"cp /System/gfx/hang/{name} {STORE}/{name}", 20, expected_status=0)
        out = guest.command("live_start /System/gfx/order", 60, expected_status=1)
        linux_gui.check(count(BACK) == 2, f"the desktop did not come back from a hanging driver: {out!r}")
        print("PASS back from a driver that hangs", flush=True)
        shown(guest, args.output, "after-hang")
        guest.command(f"rm -r {STORE}", 20, expected_status=0)

        guest.command(f"driverctl package-install {AT} /System/gfx/good/{inf}", 120, expected_status=0)
        linux_gui.check(count(ON) == 2, "not taken over after the hang")
        print("PASS live on again", flush=True)
        shown(guest, args.output, "live-again")
        guest.command("sync", 20)
    with linux_gui.boot(boot, disk, cpus=2) as guest:
        guest.offset = 0
        guest.wait(ON, 90)
        print("PASS the driver starts by itself after a restart", flush=True)
        shown(guest, args.output, "after-restart")
    disk.unlink(missing_ok=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--compositor", default="/System/compositor/compositor", help="its place in the image")
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
