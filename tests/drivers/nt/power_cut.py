#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Cut the power while a graphics driver starts, and look at the next starts (Linux/KVM, OVMF).

    python3 tests/drivers/nt/power_cut.py --package viogpudo/w11/amd64 --kernel KERNEL.elf --output DIR [CASE...]

QEMU is killed at several moments of the first start of a driver. After each cut the
computer starts twice, with the former display and without another try. Killing
QEMU only proves that the record has left anyOS: what was written without a flush
stays in the memory of the host. So the case "marker" also reads what
anyOS says about the record and counts the flushes that the disk has received.
The cases with a card beside the desktop use gpusim.c, whose card is only a model, in
the place of a second VirtIO GPU. "real" and "only" have a card with the numbers of AMD. None of this proves anything about a real card.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from package import REPO
from setup_handover import programs
from run import Guest
from live import start_program
import linux_gui
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

RECORDS = "/System/Drivers/nt.cards"
LOADED = b": loaded at"
ON = b"NT display: the desktop is on this card"
FIRST_WORK = b"NT display: the card has finished its first work"
REFUSED = b"NT display: drivers of real cards are only stored, order ignored"
DRAWS = b"NT display: the card draws, proven"
VIOGPU, AMD = "1af4:1050 1100:1af4 01", "1002:5046 1100:1af4 00"
PROGRAMS = ("driverctl", "svc", "compositor", "devicemanager", "notifyd", "wxe")
DESKTOP = ["-vga", "none", "-device", "virtio-vga,xres=1024,yres=768,addr=8"]
SECOND = ["-vga", "std", "-device", "virtio-gpu-pci,addr=8"]


class Asked(Guest):
    """The card beside the desktop has no driver of anyOS, so Settings asks at the
    first start. The question takes the keyboard until it is closed."""

    def open_terminal(self):
        text = rb"first_present tid=[\s\S]{0,256}?\bsize=560x\d+\b"
        try:
            self.wait(text, 25)
        except TimeoutError:
            pass
        else:
            time.sleep(1)
            self.key("esc")
            time.sleep(1)
        super().open_terminal()


class Machine:
    """One disk that lives through several starts"""

    def __init__(self, args, work, files, name, cards):
        self.args, self.name, self.cards = args, name, cards
        self.output = args.output / name
        self.output.mkdir(parents=True, exist_ok=True)
        self.disk = self.output / "vm.qcow2"
        self.disk.unlink(missing_ok=True)
        base = args.base.resolve(strict=True)
        overlay(base, self.disk, files)
        inject_esp_kernel(base / DISK, self.disk, work / "kernel.bin")
        self.log = self.output / "verify.log"

    def qemu(self, command):
        command = [w.replace("cache=unsafe", "cache=writeback") for w in command]
        at = command.index("-vga")
        # The cards of the case instead of the usual one
        command[at:at + 2] = self.cards
        trace = self.output / "disk.trace"
        trace.unlink(missing_ok=True)
        return command + ["-machine", "q35", "-trace", "enable=ide_bus_exec_cmd", "-D", str(trace)]

    def flushed(self):
        """anyOS says that the disk took the record before the driver was loaded, and
        the disk was really asked to flush by then."""
        before = self.log.read_bytes().split(LOADED)[0]
        said = re.search(rb"path=/System/Drivers/nt.cards/[0-9]\S+ [^\n]*durable=true", before)
        trace = (self.output / "disk.trace").read_text(errors="replace")
        asked = len(re.findall(r"IDE exec cmd: .*cmd 0xe[7a]\b", trace))
        print(f"   {self.name}: record durable: {bool(said)}, {asked} flushes at the disk", flush=True)
        return said and asked

    def start(self, fresh=False):
        os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"AMD-Intel/{self.name}"
        os.environ.pop("GUEST_SCREEN", None)
        linux_gui.Guest = Asked if "std" in self.cards else Guest
        boot = argparse.Namespace(output=self.output, qemu="qemu-system-x86_64", ovmf=self.args.ovmf,
                                  host_gpu=None, persistent_overlay=True, adjust_qemu=self.qemu)
        return linux_gui.boot(boot, self.disk, fresh=fresh, cpus=2)

    def count(self, text):
        return self.log.read_bytes().count(text)

    def until(self, text, seconds, times=1):
        for _ in range(seconds * 50):
            if self.count(text) >= times:
                return
            time.sleep(.02)
        linux_gui.check(False, f"{self.name}: no {text.decode()}")

    def cut(self, guest):
        guest.process.kill()
        guest.process.wait(10)
        print(f"   {self.name}: power cut", flush=True)

    def record(self, guest, slot="00-08-0"):
        return guest.command(f"cat {RECORDS}/{slot}", 20).split(b"\n")

    def quiet_starts(self, wanted, again=None):
        """Two more starts: the desktop works, nothing was loaded, the record says why."""
        for turn in (1, 2):
            with self.start() as guest:
                time.sleep(20)
                linux_gui.check(self.count(LOADED) == 0, f"{self.name}: start {turn} tried again")
                text = b"\n".join(self.record(guest))
                linux_gui.check(wanted in text, f"{self.name}: start {turn}: {text!r}")
                if again:
                    out = guest.command(again, 60)
                    linux_gui.check(b"attempt: Failed" in out and self.count(LOADED) == 0,
                                    f"{self.name}: started again by hand: {out!r}")
                guest.screenshot(f"next-{turn}")
                guest.command("sync", 20)
        print(f"PASS {self.name}: two starts with the former display and without another try", flush=True)


def desktop(machine, inf, moment):
    """The signed driver of the virtual card that shows the desktop"""
    with machine.start(fresh=True) as guest:
        guest.enter(f"driverctl package-install 00:08.0 /System/gfx/good/{inf}")
        machine.until(LOADED if moment == "marker" else ON, 120)
        if moment == "marker":
            linux_gui.check(machine.flushed(), "the record was not flushed before the start")
        elif moment == "works":
            time.sleep(40)
            text = b"\n".join(machine.record(guest))
            linux_gui.check(b" works" in text, f"not passed: {text!r}")
        elif moment == "picture":
            time.sleep(5)
        machine.cut(guest)
    if moment == "works":
        # It has worked, so there is one more try, and that is cut too.
        with machine.start() as guest:
            machine.until(ON, 90)
            print("PASS works: one more try", flush=True)
            machine.cut(guest)
    machine.quiet_starts(b" failed")


def beside(machine, letter):
    """A card with 3D beside the desktop, whose first picture goes wrong"""
    order = "/System/gfx/order"
    with machine.start(fresh=True) as guest:
        install(guest, letter)
        if letter == "k":
            guest.enter(f"live_start yes {order}")
            machine.until(FIRST_WORK, 60)
            linux_gui.check(not machine.count(DRAWS), "the self test was over already")
            machine.cut(guest)
        else:
            out = guest.command(f"live_start yes {order}", 180)
            good = letter == "g"
            linux_gui.check((b"attempt: Active" if good else b"attempt: Failed") in out, f"{letter}: {out!r}")
            linux_gui.check(machine.count(DRAWS) == good, f"{letter}: the self test")
            text = b"\n".join(machine.record(guest))
            linux_gui.check((b" trying" if good else b" failed") in text, f"{letter}: {text!r}")
            guest.screenshot("after")
            guest.command("sync", 20)
            print(f"PASS {machine.name}: {'runs' if good else 'ended, the desktop goes on'}", flush=True)
            if good:
                machine.cut(guest)
    machine.quiet_starts(b" failed", f"live_start card {order}")


def only_card(machine):
    """The only card of the computer keeps the driver of anyOS, also if the firmware does
    not tell whose picture it is."""
    with machine.start(fresh=True) as guest:
        install(guest, "g", "1002-5046")
        out = guest.command("live_start yes /System/gfx/order-amd", 60)
        linux_gui.check(b"usable: false" in out and b"attempt: Kept" in out, f"the desktop card: {out!r}")
        # Also without the rule and the record in between
        out = guest.command("live_start /System/gfx/order-amd-live", 60, expected_status=1)
        linux_gui.check(not machine.count(LOADED), f"the kernel started it: {out!r}")
        # The lock for real cards comes first. Without it the card itself is the reason.
        reason = b"live start: -38" in out if machine.args.real_cards else machine.count(REFUSED) == 1
        linux_gui.check(reason, f"not for the expected reason: {out!r}")
        guest.screenshot("kept")
    print("PASS only: the driver of the only card is stored, not started", flush=True)


def install(guest, letter, card="1af4-1050"):
    folder = f"/System/Drivers/nt/{card}"
    guest.command(f"mkdir {folder}", 20)
    guest.command(f"cp /System/gfx/gpusim.sys {folder}/gpusim.sys", 20, expected_status=0)
    guest.command(f"cp /System/gfx/{letter}.conf {folder}/driver.conf", 20, expected_status=0)


def real(machine):
    """In this version no way starts the driver of a real card: not the rule, also with
    a yes, not an order for the running system, not one for the next start. With
    --real-cards the same two orders have to load it, so nothing else stops them."""
    order, allowed = "/System/gfx/order-amd", machine.args.real_cards

    def look(way):
        if allowed:
            machine.until(LOADED, 30)
        linux_gui.check(machine.count(REFUSED) == (not allowed), f"{way}: the lock for real cards")
        linux_gui.check(bool(machine.count(LOADED)) == allowed, f"{way}: loaded or not")
        print(f"PASS real: {way}: {'loaded' if allowed else 'refused'}", flush=True)

    with machine.start(fresh=True) as guest:
        install(guest, "g", "1002-5046")
        for word in ("card", "yes"):
            out = guest.command(f"live_start {word} {order}", 60)
            linux_gui.check(b"attempt: Kept" in out and not machine.count(LOADED), f"{word}: {out!r}")
        guest.enter(f"live_start {order}-live")
        time.sleep(5)
        look("the running system")
        guest.command(f"cp {order} /System/Drivers/nt.display", 20, expected_status=0)
        guest.command("sync", 20)
    with machine.start() as guest:
        time.sleep(20)
        look("the next start")
        guest.command("cat /System/Drivers/nt.display", 20, expected_status=1)
        guest.screenshot("next")
        guest.command("sync", 20)
    if not allowed:
        with machine.start() as guest:
            time.sleep(20)
            linux_gui.check(not machine.count(LOADED), "the start after that")


def two(machine):
    """Two equal cards in their self test at the same time"""
    with machine.start(fresh=True) as guest:
        install(guest, "h")
        guest.enter("live_start two /System/gfx/order /System/gfx/order9")
        machine.until(FIRST_WORK, 60, 2)
        machine.cut(guest)
    with machine.start() as guest:
        time.sleep(20)
        for slot in ("00-08-0", "00-09-0"):
            text = b"\n".join(machine.record(guest, slot))
            linux_gui.check(b" failed" in text, f"two: {slot}: {text!r}")
        # Without a new yes, which would allow another try
        for order in ("order", "order9"):
            out = guest.command(f"live_start card /System/gfx/{order}", 60)
            linux_gui.check(b"attempt: Failed" in out and not machine.count(LOADED), f"{order}: tried again: {out!r}")
        guest.command("sync", 20)
    machine.quiet_starts(b" failed")


def many(machine):
    """The watch finds a driver that hangs, 20 times in a row."""
    with machine.start(fresh=True) as guest:
        install(guest, "h")
        for turn in range(1, 21):
            out = guest.command("live_start yes /System/gfx/order", 180)
            linux_gui.check(b"attempt: Failed" in out and machine.count(LOADED) == turn, f"start {turn}: {out!r}")
        guest.command("sync", 20)
        guest.screenshot("after")
    print("PASS many: 20 drivers that hang, each ended and noted", flush=True)


# Case: cards, what happens
CASES = {
    "marker": (DESKTOP, None), "picture": (DESKTOP, None), "works": (DESKTOP, None),
    "selftest": (SECOND, "k"), "hang": (SECOND, "h"), "crash": (SECOND, "c"), "wrong": (SECOND, "w"),
    "runs": (SECOND, "g"),
    # OVMF has no driver for ati-vga. Its picture is in main memory, so anyOS cannot
    # know that it is not the one of the only card.
    "only": (["-vga", "none", "-device", "ramfb", "-device", "ati-vga,addr=8"], None),
    "real": (["-vga", "std", "-device", "ati-vga,addr=8"], None),
    "two": ([*SECOND, "-device", "virtio-gpu-pci,addr=9"], None), "many": (SECOND, None),
}


def run(args, work):
    anyelf = args.base.resolve(strict=True) / "buildsystem/anyelf"
    built = programs(work, anyelf, PROGRAMS)
    tool = start_program(work, anyelf)
    subprocess.run(["bash", REPO / "tests/drivers/nt/build.sh", work / "own"], check=True)
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    model = work / "own/gpusim.sys"
    order = work / "order"
    order.write_text(f"00:08.0 {VIOGPU} {hashlib.sha256(model.read_bytes()).hexdigest()}\n")
    amd = work / "order-amd"
    amd.write_text(order.read_text().replace(VIOGPU, AMD))
    # The kernel tells an order for the running system from one for the next start.
    amd_live = work / "order-amd-live"
    amd_live.write_text(amd.read_text().rstrip() + " live\n")
    other = work / "order9"
    other.write_text(order.read_text().replace("00:08.0", "00:09.0"))
    files = [(flat, "/System/kernel.bin"), (built["driverctl"], "/System/bin/driverctl"),
             (built["svc"], "/System/bin/svc"), (built["notifyd"], "/System/notifyd"),
             (built["wxe"], "/System/bin/wxe"), (tool, "/System/bin/live_start"),
             (built["compositor"], args.compositor),
             (built["devicemanager"], "/Applications/Device Manager.app/Device Manager"),
             (order, "/System/gfx/order"), (other, "/System/gfx/order9"),
             (amd, "/System/gfx/order-amd"), (amd_live, "/System/gfx/order-amd-live"), (model, "/System/gfx/gpusim.sys")]
    # The self test is cut while the card hangs, so that it surely runs.
    for letter, name in {"k": "Simh", "h": "Simh", "c": "Simc", "w": "Simw", "g": "Simg"}.items():
        about = work / f"{letter}.conf"
        about.write_text(f"service={name}\nimage=gpusim.sys\nclass=display\nmatch=1AF4:1050\nmatch=1002:5046\n")
        files.append((about, f"/System/gfx/{letter}.conf"))
    package = sorted(p for p in args.package.iterdir() if p.suffix != ".pdb")
    files += [(p, f"/System/gfx/good/{p.name}") for p in package]
    inf = next(p.name for p in package if p.suffix == ".inf")
    if args.anyui:
        files.append((args.anyui, "/Libraries/libanyui.so"))
    for case in args.cases:
        cards, letter = CASES[case]
        machine = Machine(args, work, files, case, cards)
        try:
            if letter:
                beside(machine, letter)
            elif case in ("only", "real", "two", "many"):
                {"only": only_card, "real": real, "two": two, "many": many}[case](machine)
            else:
                desktop(machine, inf, case)
        finally:
            machine.disk.unlink(missing_ok=True)
        print("PASS", case, flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("--package", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=REPO / "build/common-base/current")
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    cli.add_argument("--kernel", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, help="libanyui.so, if the image has an older one")
    cli.add_argument("--compositor", default="/System/compositor/compositor", help="its place in the image")
    cli.add_argument("--real-cards", action="store_true",
                     help="the kernel has the feature display-real-card-test (only for real and only)")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("cases", nargs="*", default=list(CASES), metavar="CASE", help=", ".join(CASES))
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
