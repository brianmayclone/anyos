#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Move the desktop to a Windows display driver and back while anyOS runs (Linux/KVM, OVMF).

    python3 tests/drivers/nt/live.py --package viogpudo/w11/amd64 --kernel KERNEL.elf --output DIR

The VM has one card, which shows the desktop with the driver of anyOS. The signed
package from virtio-win is installed, takes over, and is removed. Then a driver
of our own fails in several places, and the desktop has to come back each time,
also if the compositor does not follow. At last the good driver starts by itself
after a restart, and stays off once it is noted that no picture came back. No step restarts the desktop. The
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
ALONE = b"NT display: the compositor does not follow"
LOADED = b": loaded at"
AT = "00:08.0"
RECORD = "/System/Drivers/nt.cards/00-08-0"
# Letter of display_faults.c: what goes wrong, and whether a picture came before
FAULTS = {"h": ("a loop in the start", False), "s": ("a wait at DISPATCH_LEVEL", False),
          "f": ("an error in the start", False), "c": ("a crash after the first picture", True),
          "l": ("a loop after the first picture", True)}
# push rax; the call for sleep (726, 3); exit. As in tests/power/sleep_soak.py
SLEEP = bytes.fromhex("5048c7c0d602000048c7c3030000004d31d20f0548c7c0010000004831db0f05")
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
    faulty = work / "own/display_faults.sys"
    order = work / "order"
    order.write_text(f"{AT} 1af4:1050 1100:1af4 01 {hashlib.sha256(faulty.read_bytes()).hexdigest()}\n")
    files = [(flat, "/System/kernel.bin"), (built["driverctl"], "/System/bin/driverctl"),
             (built["svc"], "/System/bin/svc"), (built["notifyd"], "/System/notifyd"),
             (built["wxe"], "/System/bin/wxe"), (tool, "/System/bin/live_start"),
             (built["compositor"], args.compositor),
             (built["devicemanager"], "/Applications/Device Manager.app/Device Manager"),
             (order, "/System/gfx/order"), (faulty, "/System/gfx/faulty.sys")]
    asleep = work / "sleepnow"
    asleep.write_bytes(SLEEP)
    files.append((asleep, "/System/bin/sleepnow"))
    for letter in FAULTS:
        about = work / f"{letter}.conf"
        about.write_text(f"service=Test{letter}\nimage=faulty.sys\nclass=display\nmatch=1AF4:1050\n")
        files.append((about, f"/System/gfx/{letter}.conf"))
    package = sorted(p for p in args.package.iterdir() if p.suffix != ".pdb")
    files += [(p, f"/System/gfx/good/{p.name}") for p in package]
    inf = next(p.name for p in package if p.suffix == ".inf")
    disk = args.output / "vm.qcow2"
    disk.unlink(missing_ok=True)
    overlay(base, disk, [*files, *([(args.anyui, "/Libraries/libanyui.so")] if args.anyui else [])])
    inject_esp_kernel(base / DISK, disk, flat)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = "AMD-Intel/Live"
    os.environ["GUEST_SCREEN"] = "1024x768"
    boot = argparse.Namespace(output=args.output, qemu="qemu-system-x86_64", ovmf=args.ovmf, host_gpu=None,
                              persistent_overlay=True,
                              adjust_qemu=lambda c: [w + ",addr=8" if w.startswith("virtio-vga") else w for w in c]
                              + ["-machine", "q35", "-global", "ICH9-LPC.disable_s3=0"])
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
        time.sleep(35)
        works = guest.command(f"cat {RECORD}", 20)
        linux_gui.check(b" works" in works, f"not remembered as good: {works!r}")
        guest.command("cat /System/Drivers/nt.running", 20, expected_status=0)
        guest.command(f"driverctl package-remove {AT}", 60, expected_status=0)
        guest.command("cat /System/Drivers/nt.running", 20, expected_status=1)
        linux_gui.check(count(BACK) == 1, "the desktop did not come back")
        print("PASS live back", flush=True)
        shown(guest, args.output, "live-back")

        guest.command(f"mkdir {STORE}", 20)
        guest.command(f"cp /System/gfx/faulty.sys {STORE}/faulty.sys", 20, expected_status=0)
        backs = 1
        for letter, (what, picture) in FAULTS.items():
            guest.command(f"cp /System/gfx/{letter}.conf {STORE}/driver.conf", 20, expected_status=0)
            # With a picture first, the desktop answers nobody until it is back.
            backs += 1
            before = count(ON)
            if picture:
                guest.enter("live_start /System/gfx/order")
            else:
                guest.command("live_start /System/gfx/order", 60, expected_status=1)
            for _ in range(200):
                if count(BACK) == backs:
                    break
                time.sleep(.1)
            linux_gui.check(count(BACK) == backs, f"the desktop did not come back from {what}")
            linux_gui.check(count(ON) - before == picture, f"{what}: the wrong place")
            time.sleep(3)
            print("PASS back from", what, flush=True)
            shown(guest, args.output, f"after-{letter}")
        linux_gui.check(count(BACK) == backs, "the desktop came back more than once")
        loaded = count(LOADED)
        guest.command("live_start alone /System/gfx/order", 60, expected_status=1)
        linux_gui.check(count(ALONE) == 1 and count(LOADED) == loaded, "a start without the compositor")
        print("PASS nothing changes if the compositor does not follow", flush=True)
        shown(guest, args.output, "not-followed")
        guest.command(f"rm -r {STORE}", 20, expected_status=0)

        before = count(ON)
        guest.command(f"driverctl package-install {AT} /System/gfx/good/{inf}", 120, expected_status=0)
        linux_gui.check(count(ON) == before + 1, "not taken over after the failures")
        print("PASS live on again", flush=True)
        shown(guest, args.output, "live-again")
        guest.command("sync", 20)
    with linux_gui.boot(boot, disk, cpus=2) as guest:
        guest.offset = 0
        guest.wait(ON, 90)
        print("PASS the driver starts by itself after a restart", flush=True)
        shown(guest, args.output, "after-restart")
        guest.command("touch /System/Drivers/nt.failed", 20, expected_status=0)
        guest.command("sync", 20)
        # Locks the session, so it comes last.
        guest.enter("sleepnow")
        guest.wait(rb"\[sleep\] devices stay on: Windows: VioGpuDod is in use", 30)
        print("PASS the computer keeps the card on while it sleeps", flush=True)
    with linux_gui.boot(boot, disk, cpus=2) as guest:
        time.sleep(15)
        linux_gui.check(count(ON) == 0, "a driver that left the screen dark started again")
        works = guest.command(f"cat {RECORD}", 20)
        linux_gui.check(b" failed" in works, f"not remembered as failed: {works!r}")
        guest.command("cat /System/Drivers/nt.failed", 20, expected_status=1)
        print("PASS a driver that left the screen dark stays off", flush=True)
    disk.unlink(missing_ok=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
    cli.add_argument("--compositor", default="/System/compositor/compositor", help="its place in the image")
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
