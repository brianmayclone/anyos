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
the place of a second VirtIO GPU. "real" and "only" have a card with the numbers of AMD.
--cards 8086:1234,10de:1234 gives the two virtual cards other numbers, as in a notebook. That
needs a kernel with display-disguise-test, built with the same text in ANYOS_TEST_CARDS.
None of this proves anything about a real card.
"""
import argparse
from collections import Counter
import hashlib
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time

from package import REPO
from setup_handover import programs
from run import Guest
from live import start_program
import card_panel
import linux_gui
import windows_display_visit
import windows_display_work
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel

RECORDS = "/System/Drivers/nt.cards"
LOADED = b": loaded at"
ON = b"NT display: the desktop is on this card"
FIRST_WORK = b"NT display: the card has finished its first work"
NO_INTERRUPTS = b"device offers no usable message interrupts"
STOPPED = b"NT display: stopped with 0x0"
CUT_OFF = b"NT display: the driver did not stop its card, it is cut off"
SILENT = b"NT display: stopped, the driver does not answer"
DRAWS = b"NT display: the card draws, proven"
SEEN = b"graphics: somebody has seen the picture"
UNSEEN = b"graphics: no picture was confirmed"
VIOGPU, AMD = "1af4:1050 1100:1af4 01", "1002:5046 1100:1af4 00"
# The folders of the drivers for the cards in place 8 and 9, see --cards
CARDS = ["1af4-1050", "1af4-1050"]
PROGRAMS = ("init", "driverctl", "svc", "compositor", "devicemanager", "notifyd", "wxe", "settings")
DESKTOP = ["-vga", "none", "-device", "virtio-vga,xres=1024,yres=768,addr=8"]
SECOND = ["-vga", "std", "-device", "virtio-gpu-pci,addr=8"]
# In place 01:00.0, like a card in a slot. Only there QEMU gives it a reset of its own.
BEHIND = ["-vga", "std", "-device", "pcie-root-port,id=behind,addr=8", "-device", "virtio-gpu-pci,bus=behind"]


class Asked(Guest):
    """The card beside the desktop has no driver of anyOS, so Settings asks at the
    first start. The question takes the keyboard until it is closed."""

    def open_terminal(self):
        text = rb"first_present tid=[\s\S]{0,256}?\bsize=560x\d+\b"
        # On a busy host the question comes later than that. Each key goes to it from then on,
        # so the terminal does not open. A wait without success starts at the same place again.
        for patience in (25, 1, 1, 1, 1):
            try:
                self.wait(text, patience)
            except TimeoutError:
                pass
            else:
                time.sleep(1)
                self.key("esc")
                time.sleep(1)
            try:
                return super().open_terminal(attempts=2)
            except TimeoutError as why:
                last = why
        raise last


class Unsigned(Guest):
    """Nobody signs in."""

    def login(self, *_, boot_keys=("v",), **__):
        self.wait(rb"\[UEFI\] Framebuffer:")
        time.sleep(1)
        for key in boot_keys:
            self.key(key)
        self.wait_login_ready()

    def open_terminal(self):
        pass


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
        self.cuts = True

    def qemu(self, command):
        if self.cuts:
            # What the disk has confirmed must survive the end of QEMU. The others do not wait
            # for the drive of this computer, which takes seconds when it is busy.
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

    def start(self, fresh=False, cpus=2, sign_in=True):
        os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"AMD-Intel/{self.name}"
        os.environ.pop("GUEST_SCREEN", None)
        linux_gui.Guest = Unsigned if not sign_in else Asked if {"std", "virtio-gpu-pci,addr=9"} & set(self.cards) else Guest
        boot = argparse.Namespace(output=self.output, qemu="qemu-system-x86_64", ovmf=self.args.ovmf,
                                  host_gpu=None, persistent_overlay=True, adjust_qemu=self.qemu)
        return linux_gui.boot(boot, self.disk, fresh=fresh, cpus=cpus)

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
        return guest.command(f"cat {RECORDS}/{slot}", 90).split(b"\n")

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
                guest.command("sync", 90)
        print(f"PASS {self.name}: two starts with the former display and without another try", flush=True)


def question(machine, guest, name):
    """The window that asks whether somebody can see the picture"""
    machine.until(b"settings: asks for the picture of a new graphics driver", 60)
    time.sleep(3)
    guest.screenshot(name)


def confirm(machine, guest):
    question(machine, guest, "question")
    # No button has the keys at first. Return alone must not confirm anything.
    guest.key("ret")
    time.sleep(1)
    linux_gui.check(machine.count(SEEN) == 0, "Return confirmed a picture that nobody looked at")
    guest.key("tab")
    guest.key("ret")
    machine.until(SEEN, 10)


def unanswered(machine, guest):
    # -no-reboot: QEMU ends when the computer restarts.
    guest.process.wait(60)
    linux_gui.check(machine.count(UNSEEN) == 1, "the restart had another reason")


def sight(machine, inf):
    """The driver shows the desktop, and nobody says so: one restart with the former display,
    and a message with the way back. At the sign-in screen the question waits until somebody
    is there. Later somebody confirms the picture, and the question never comes again."""
    with machine.start(fresh=True) as guest:
        guest.enter(f"driverctl package-install 00:08.0 /System/gfx/good/{inf}")
        machine.until(ON, 120)
        question(machine, guest, "question")
        unanswered(machine, guest)
        print("PASS sight: no answer, one restart", flush=True)
    with machine.start() as guest:
        machine.until(b"notifyd: show notification", 30)
        guest.screenshot("message")
        linux_gui.check(machine.count(LOADED) == 0, "another try after the restart")
        linux_gui.check(b" failed" in b"\n".join(machine.record(guest)), "the driver was not given up")
        guest.command("sync", 20)
        # Its window takes the keyboard.
        guest.enter("/Applications/Settings.app/Settings --display &")
        time.sleep(8)
        guest.screenshot("settings")
    with machine.start() as guest:
        linux_gui.check(machine.count(LOADED) == 0, "another try at a later start")
        # As if it was never tried
        guest.command(f"rm {RECORDS}/00-08-0", 20, expected_status=0)
        guest.command("sync", 20)
    with machine.start(sign_in=False) as guest:
        machine.until(ON, 60)
        question(machine, guest, "sign-in")
        time.sleep(40)
        linux_gui.check(guest.process.poll() is None and machine.count(UNSEEN) == 0, "a restart although nobody is there")
        print("PASS sight: it waits for somebody", flush=True)
        guest.key("shift")
        time.sleep(3)
        guest.screenshot("somebody")
        unanswered(machine, guest)
        print("PASS sight: then it counts", flush=True)
    with machine.start() as guest:
        linux_gui.check(machine.count(LOADED) == 0, "another try after the second restart")
        guest.enter("driverctl graphics-use on 00:08.0")
        machine.until(ON, 90)
        confirm(machine, guest)
        # Thirty seconds by the clock of the guest, which is slow while the computer is busy
        for _ in range(12):
            time.sleep(10)
            passed = b" works" in b"\n".join(machine.record(guest))
            if passed:
                break
        linux_gui.check(passed, "not passed after the yes")
        guest.command("sync", 20)
        print("PASS sight: somebody has seen it", flush=True)
    with machine.start() as guest:
        machine.until(ON, 60)
        time.sleep(35)
        linux_gui.check(machine.count(b"settings: asks for the picture") == 0, "asked again")
        linux_gui.check(guest.process.poll() is None, "a restart after the yes")
        guest.screenshot("no-question")


def desktop(machine, inf, moment):
    """The signed driver of the virtual card that shows the desktop"""
    with machine.start(fresh=True) as guest:
        guest.enter(f"driverctl package-install 00:08.0 /System/gfx/good/{inf}")
        machine.until(LOADED if moment == "marker" else ON, 120)
        if moment == "marker":
            linux_gui.check(machine.flushed(), "the record was not flushed before the start")
        elif moment == "works":
            confirm(machine, guest)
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
            if letter == "r":
                linux_gui.check(machine.count(SILENT) == 1, "the driver that never came back was not stopped")
                # The next driver on this card has its own ten seconds.
                guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
                guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
                machine.until(DRAWS, 60)
                time.sleep(16)
                linux_gui.check(machine.count(SILENT) == 1, "the driver after it was stopped too")
                guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
                linux_gui.check(machine.count(STOPPED) == 1, "the driver after it did not run any more")
            guest.screenshot("after")
            guest.command("sync", 90)
            print(f"PASS {machine.name}: {'runs' if good else 'ended, the desktop goes on'}", flush=True)
            if good:
                machine.cut(guest)
    machine.quiet_starts(b" failed", f"live_start card {order}")


def moved(machine):
    """A start in the running system shows the second test picture on an order for it, and
    none without. The kernel reads it back from the memory of the card."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        for turn, order in enumerate(("order-live", "order-second", "order-live", "order-second"), 1):
            guest.command(f"live_start /System/gfx/{order}", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
            shown = turn // 2
            linux_gui.check(machine.count(b"handed over, moved by 64") == shown and machine.count(b"handed over") == shown
                            and machine.count(b"the output shows memory with 0 wrong points, Ok") == shown,
                            f"turn {turn}: wrong picture")
    print("PASS moved", flush=True)


def found(machine):
    """A driver finds its monitor late: with a report, without one, or only when it may disturb
    pictures. The kernel asks as often as that takes. It does not ask again after an error, or
    without a report if nobody needs a monitor."""
    logs = []
    cases = (("g", "second", "fc"), ("o", "second", "fc"), ("u", "second", "ffc"), ("u", "first", "ffc"), ("a", "second", "fw"), ("e", "second", "w"),
             ("o", "live", "f"))
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        for turn, (letter, order, answers) in enumerate(cases, 1):
            guest.command(f"cp /System/gfx/{letter}.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
            before = len(machine.log.read_bytes())
            guest.command(f"live_start /System/gfx/order-{order}", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
            news = machine.log.read_bytes()[before:]
            moved = (64 if order == "second" else 0) if answers.endswith("c") else None
            linux_gui.check(card_panel.check_discovery(news, moved),
                            f"{letter} {order}: expected displacement {moved} and a clean stop")
            print(f"   found: {letter} {order}: picture {moved is not None}", flush=True)
            logs.append(news)
    for (letter, order, answers), news in zip(cases, logs):
        said = re.findall(rb"output \d connector 0x5 (\w)[a-z ]* \(0x\w+\), question \d", news)
        linux_gui.check(b"".join(said).decode() == answers, f"{letter} {order}: answers {said}")
        linux_gui.check((b"pictures may be disturbed" in news) == (letter == "u"), f"{letter} {order}: the third question")
        if letter in ("a", "e", "o", "u"):
            linux_gui.check(b"of output 7: status 10," not in news, f"{letter}: unexpected monitor report")
        print(f"PASS found: {letter} {order}: {answers}", flush=True)


def again(machine):
    """A driver is stopped and started in the running system, several times. Each time it
    stops its card itself and draws right pictures afterwards."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        for turn in range(1, 7):
            guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            # Every second time right after the proof, otherwise while it idles. The last
            # driver starts right after the one before it, and the watch of that one
            # must not end it.
            time.sleep(15 if turn == 6 else 3 * (turn % 2))
            linux_gui.check(not machine.count(b"NT display: stopped, "), f"turn {turn}: ended by the watch")
            guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
            linux_gui.check(machine.count(STOPPED) == turn and not machine.count(CUT_OFF),
                            f"turn {turn}: the driver did not stop its card itself")
        print("PASS again: six times started and stopped", flush=True)
        guest.command("sync", 90)
    with machine.start(fresh=True) as guest:
        guest.command(f"cp /System/gfx/s.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.command("live_start stop /System/gfx/order", 90, expected_status=0)
        linux_gui.check(machine.count(CUT_OFF) == 1 and not machine.count(STOPPED), "a stop that never ends")
        guest.command("ls /System/bin", 90, expected_status=0)
        guest.screenshot("after")
    print("PASS again: one that never stops its card is cut off", flush=True)
    with machine.start(fresh=True) as guest:
        for turn in (1, 2):
            guest.command(f"cp /System/gfx/l.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
            guest.enter("live_start /System/gfx/order-live")
            machine.until(b"exception in driver code", 60, turn)
            time.sleep(1)
        # Nothing of the two that crashed is left.
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        time.sleep(12)
        linux_gui.check(not machine.count(b"NT display: stopped, "), "the driver after a crash was ended")
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "the driver after a crash")
    print("PASS again: after a crash beside a thread in a loop the next one works", flush=True)


def busy(machine):
    """A Windows program works on the card without a pause while the driver is stopped. It
    gets errors instead of waiting for ever, and the next driver gives it nothing."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        for turn in range(1, 4):
            guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            # It ends with 78 once it has seen everything that it has to see.
            guest.enter("wxe run /system/bin/endless.exe &")
            time.sleep(6 + turn)
            linux_gui.check(machine.count(b"wxe run: process") == turn - 1, f"turn {turn}: the program ended too early")
            # Both end at the same time, so the next result may be the one of either.
            guest.enter("live_start stop /System/gfx/order")
            machine.until(b"stopped: true", 40, turn)
            linux_gui.check(machine.count(STOPPED) == turn and not machine.count(CUT_OFF), f"turn {turn}: not stopped cleanly")
            machine.until(b"exited with 78", 20, turn)
            time.sleep(1)
            print(f"PASS busy: turn {turn}", flush=True)
        guest.screenshot("after")


def blind(machine):
    """A card without outputs beside the desktop, as the second one of many notebooks. Nobody
    asks for a monitor, the driver stays, and programs of both widths draw on it."""
    with machine.start(fresh=True) as guest:
        install(guest, "9")
        guest.command("wxe setup", 120, expected_status=0)
        out = guest.command("live_start yes /System/gfx/order", 180)
        linux_gui.check(b"attempt: Active" in out and machine.count(DRAWS) == 1, f"not active: {out!r}")
        linux_gui.check(machine.count(b"NT display: started, 0 pictures, 0 outputs") == 1, "the card has outputs")
        text = b"\n".join(machine.record(guest))
        linux_gui.check(b" trying" in text and b" failed" not in text, f"the record: {text!r}")
        for bits in (64, 32):
            # It ends with 77 once all its points are right and its private data came back.
            guest.command(f"wxe run /system/bin/work{bits}.exe", 120, expected_status=77)
            print(f"PASS blind: a program with {bits} bits draws on it", flush=True)
        time.sleep(12)     # longer than the watch waits for a sign of the driver
        linux_gui.check(not machine.count(STOPPED) and not machine.count(SILENT) and not machine.count(ON), "the driver did not stay")
        guest.screenshot("after")
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "no clean stop")


def lent_crash(machine):
    """The driver crashes while the card works for a program that has lent it memory. The
    program gets errors and ends, the system goes on, and the next driver works with the
    same kind of program."""
    with machine.start(fresh=True) as guest:
        install(guest, "j")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        linux_gui.check(not machine.count(b"exception in driver code"), "the driver crashed before the program came")
        guest.enter("wxe run /system/bin/endless.exe &")
        machine.until(b"exception in driver code", 60)
        # 78: it was in its loop, so the memory was lent, and it has seen every error.
        machine.until(b"exited with 78", 60)
        # The shell tells about the program that has just ended with its next line. That status
        # is not the one of a command here, and each command has to end with 0.
        guest.enter("sync")
        time.sleep(3)
        guest.command("ls /System/bin", 90, expected_status=0)
        print("PASS lent_crash: the program has ended, the system goes on", flush=True)
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60, 2)
        guest.enter("wxe run /system/bin/endless.exe &")
        # On a busy computer loading took half a minute, and the driver had stopped before it came.
        machine.until(b"wxe spawn: '/system/bin/endless.exe'", 90, 2)
        time.sleep(6)
        linux_gui.check(machine.count(b"wxe run: process") == 1, "the second program ended too early")
        stopped = machine.count(STOPPED)
        guest.enter("live_start stop /System/gfx/order")
        machine.until(b"stopped: true", 40)
        linux_gui.check(machine.count(STOPPED) == stopped + 1, "the driver after the crash did not stop its card itself")
        machine.until(b"exited with 78", 20, 2)
        time.sleep(1)
        guest.screenshot("after")
    print("PASS lent_crash: the next driver works", flush=True)


def order(machine, name="order", good=(b"0",)):
    """Windows programs order the work of two contexts with mutexes, semaphores and older
    fences. Nobody waits for one that has ended, and the driver stops cleanly afterwards."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        for done, bits in enumerate((64, 32, 64)):
            guest.enter(f"wxe run /system/bin/{name}{bits}.exe")
            machine.until(b"wxe run: process", 60, done + 1)
            time.sleep(1)
            codes = re.findall(rb"wxe run: process \d+ exited with (\d+)", machine.log.read_bytes())[done:]
            linux_gui.check(len(codes) == 1 and codes[0] in good, f"{name}{bits}: {codes}, the number of the failed check")
            print(f"PASS {name}: PE{bits}", flush=True)
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "the driver did not stop its card itself")


def quick(machine):
    """Small work goes to the card and back 2000 times, one after the other. Three numbers,
    to compare kernels. The model works at once, so this is the time of the system."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        for _ in range(3):
            out = guest.command("wxe run /system/bin/quick.exe", 60)
            took = re.search(rb"QUICK 0*(\d+\.\d) us", out)
            linux_gui.check(took and b"exited with 0" in out, f"quick: {out!r}")
            print(f"PASS quick: {took[1].decode()} us to the card and back", flush=True)
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "the driver did not stop its card itself")


def ranges(machine):
    """Windows programs have addresses without memory, and change them in line with the
    work of a card: windows_display_ranges.c"""
    order(machine, "ranges")


def opened(machine):
    """Two devices of a Windows program share memory, two contexts get the same work, and a
    wrong address shows in the state of the device: windows_display_opened.c"""
    order(machine, "opened")


def lent(machine):
    """The card writes into memory of Windows programs, alone and as a resource, also after
    they have freed it or ended: windows_display_work.c"""
    # 77: private data gets to the driver
    order(machine, "work", (b"77",))


def hung(machine):
    """The card hangs while a Windows program has lent it memory as a resource. Only this
    program loses it, others go on, and the driver stops cleanly: windows_display_work.c"""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        # A card that hangs three times within a minute stays off.
        wanted = [(b"79",), (b"0", b"77")] * 2
        for done, good in enumerate(wanted):
            guest.enter(f"wxe run /system/bin/{'work64' if done % 2 else 'hangs'}.exe")
            machine.until(b"wxe run: process", 90, done + 1)
            time.sleep(1)
            codes = re.findall(rb"wxe run: process \d+ exited with (\d+)", machine.log.read_bytes())[done:]
            linux_gui.check(len(codes) == 1 and codes[0] in good, f"program {done}: {codes}, the number of the failed check")
            print(f"PASS hung: program {done}", flush=True)
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "the driver did not stop its card itself")


def events(machine):
    """Windows programs hear by events where the contexts of a card are, and one that waits
    without a limit wakes up when the driver is stopped: windows_display_events.c"""
    order(machine, "events")
    with machine.start(fresh=True) as guest:
        # The driver and the folders of Windows are still there.
        for done, bits in enumerate((64, 32), 1):
            guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
            machine.until(DRAWS, 60, done)
            guest.enter(f"wxe run /system/bin/events{bits}.exe w &")
            time.sleep(5)
            linux_gui.check(machine.count(b"wxe run: process") == done - 1, "the program did not wait")
            guest.enter("live_start stop /System/gfx/order")
            machine.until(b"stopped: true", 40, done)
            machine.until(b"exited with 82", 20, done)
            linux_gui.check(machine.count(STOPPED) == done and not machine.count(CUT_OFF), "not stopped cleanly")
            time.sleep(1)
            print(f"PASS events: PE{bits} wakes up when the card goes", flush=True)


def visitor(machine, guest, bits, letter, wanted, times=1):
    """Programs of windows_display_pointer.c, at the same time"""
    before = machine.count(b"wxe run: process")
    for _ in range(times):
        guest.enter(f"wxe run /system/bin/pointer{bits}.exe {letter} &")
    machine.until(b"wxe run: process", 60, before + times)
    time.sleep(.5)
    codes = re.findall(rb"wxe run: process \d+ exited with (\d+)", machine.log.read_bytes())[before:]
    linux_gui.check(codes == [b"%d" % wanted] * times, f"pointer{bits} {letter}: {codes}")


def pointer(machine):
    """Private data names memory of the program. The driver reads and writes there, and with
    a bad address the call fails, the system goes on and the next driver works."""
    starts = 0
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        for bits, letters in ((64, "tuyabckxoenwf"), (32, "tuabke")):
            for letter in letters:
                starts += 1
                guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
                machine.until(DRAWS, 60, starts)
                visitor(machine, guest, bits, "g", 80)
                linux_gui.check(machine.count(b"device stopped") == starts - 1, f"before {letter}: the driver has ended")
                visitor(machine, guest, bits, letter, 81)
                print(f"PASS pointer: PE{bits} {letter}", flush=True)
        linux_gui.check(not machine.count(b"NT display: stopped, "), "the watch has ended a driver")


def guarded(machine):
    """A driver that expects wrong addresses handles them itself, with `__try` and
    `__except`: the call fails, and the same driver goes on."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        # Two others with page faults of their own all the time
        for _ in range(2):
            guest.enter("wxe run /system/bin/pointer64.exe z &")
        time.sleep(3)
        for bits, letters in ((64, "tuyabckxoenwfffnn"), (32, "tuabke")):
            for letter in letters:
                visitor(machine, guest, bits, "! " + letter, 81)
                visitor(machine, guest, bits, "g", 80)
                linux_gui.check(not machine.count(b"device stopped"), f"{letter}: the driver has ended")
                print(f"PASS guarded: PE{bits} {letter}", flush=True)
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "not stopped cleanly")


def shared(machine):
    """The same with programs that are killed or suspended in the call or end themselves,
    and with two at once."""
    starts = 1
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        # Killed from outside in the middle of the call: the memory stays until the driver has
        # read it. A page that only the program could bring is missing for good.
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60, starts)
        for letter in "rq":
            spawned = rb"wxe spawn: '/system/bin/pointer64.exe' -> T(\d+)"
            before, calls = machine.count(b"wxe spawn: '/system/bin/pointer64.exe'"), machine.count(b"escape with 40 bytes")
            guest.enter(f"wxe run /system/bin/pointer64.exe {letter} &")
            machine.until(b"wxe spawn: '/system/bin/pointer64.exe'", 30, before + 1)
            time.sleep(1)
            thread = re.findall(spawned, machine.log.read_bytes())[-1].decode()
            # Its own word: the program ends at the same time, and has an exit code as well.
            guest.enter(f"kill {thread}")
            machine.until(f"Killed thread {thread}".encode(), 20)
            linux_gui.check(machine.count(b"escape with 40 bytes") == calls, f"{letter}: the call was over already")
            if letter == "q":
                machine.until(b"device stopped", 15, starts)
            else:
                time.sleep(8)
                linux_gui.check(machine.count(b"device stopped") == starts - 1, "the driver missed memory that was there")
                visitor(machine, guest, 64, "g", 80)
            print(f"PASS pointer: killed, {letter}", flush=True)
        # Without an error: suspended in the call, which takes effect only when it is over,
        # two programs at once, and one that ends during the call
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60, starts + 1)
        visitor(machine, guest, 64, "s", 80)
        visitor(machine, guest, 64, "m", 80)
        print("PASS pointer: suspended", flush=True)
        visitor(machine, guest, 64, "p", 80, 2)
        for turn in range(3):
            visitor(machine, guest, 64, "d", 80)
            time.sleep(3)
            visitor(machine, guest, 64, "g", 80)
        linux_gui.check(machine.count(b"device stopped") == starts, "the driver has ended without a reason")
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "not stopped cleanly")
        linux_gui.check(not machine.count(b"NT display: stopped, "), "the watch has ended a driver")
        guest.screenshot("after")


def gone(machine):
    """A program ends while the driver still has to read its memory. The driver gets what was
    there, the next program sees nothing of it, and the memory comes back."""
    with machine.start(fresh=True) as guest:
        install(guest, "g")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        # Together they take more memory than the computer has.
        for turn in range(1, 15):
            guest.command("wxe run /system/bin/leave.exe", 60, expected_status=79)
            guest.command("wxe run /system/bin/visit.exe", 60, expected_status=77)
            linux_gui.check(not machine.count(b"device stopped"), f"turn {turn}: the driver was ended")
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "not stopped cleanly")
        guest.screenshot("after")
    print("PASS gone: 14 programs ended in the middle of a call", flush=True)


def aside(machine):
    """While one card does not manage to stop, the driver of another one starts."""
    with machine.start(fresh=True) as guest:
        install(guest, "s")
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.enter("live_start stop /System/gfx/order &")
        time.sleep(3)
        guest.command("live_start /System/gfx/order9-live", 30, expected_status=0)
        machine.until(DRAWS, 25, 2)
        linux_gui.check(not machine.count(CUT_OFF), "it only started after the other card")
        machine.until(CUT_OFF, 60)
        guest.screenshot("after")
    print("PASS aside: a card starts while another one stops", flush=True)


def both(machine):
    """Two cards that do not manage to stop are cut off at the same time. Each loses its
    threads, so both can start again."""
    with machine.start(fresh=True) as guest:
        install(guest, "s")
        for order in ("order", "order9"):
            guest.command(f"live_start /System/gfx/{order}-live", 90, expected_status=0)
        machine.until(DRAWS, 60, 2)
        # The shell knows `&` only at the end of a line.
        guest.enter("live_start end /System/gfx/order /System/gfx/order9")
        machine.until(CUT_OFF, 70, 2)
        machine.until(b"stopped: true", 20, 2)
        linux_gui.check(not machine.count(b"a thread stays in the driver"), "a card stays out of use")
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        for order in ("order", "order9"):
            guest.command(f"live_start /System/gfx/{order}-live", 90, expected_status=0)
        machine.until(DRAWS, 60, 4)
        guest.screenshot("after")
    print("PASS both: two cards cut off at the same time start again", flush=True)


def starts(machine):
    """A driver that ends properly leaves its place to the next start, twelve times in a row.
    After a crash its image stays and the next one gets another place. So it does after a
    start that failed: this card cannot be reset, and may still know addresses in there."""
    def free(guest):
        words = guest.command("free", 90, expected_status=0).split()
        return int(words[words.index(b"Mem:") + 5])

    with machine.start(fresh=True) as guest:
        install(guest, "z")
        left = []
        for turn in range(1, 13):
            guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
            machine.until(b"its image is out of use", 30, turn)
            time.sleep(1)
            left.append(free(guest))
        # Each start must take its threads with it. A name that comes twelve times does not.
        names = Counter(w for line in guest.command("ps vax", 90).decode("latin1").splitlines() for w in line.split() if w.startswith("nt_"))
        print(f"   starts: threads {dict(names)}", flush=True)
        lost = left[1] - left[-1]
        print(f"   starts: free {left} KiB, lost in ten starts {lost} KiB", flush=True)
        for text, times in ((b"a new place for its image", 1), (b"the former place for its image", 11)):
            linux_gui.check(machine.count(text) == times, f"not {times} times: {text.decode()}")
        linux_gui.check(machine.count(b"1 locks") == 12, "the lock in its data")
        linux_gui.check(lost < 4096, f"{lost} KiB are lost")
        guest.command("sync", 90)
    print("PASS starts: twelve times", flush=True)
    for letter, why in (("l", "a crash"), ("f", "a start that failed")):
        another_place(machine, letter, why)


def another_place(machine, letter, why):
    with machine.start(fresh=True) as guest:
        for turn in range(1, 4):
            install(guest, letter)
            guest.enter("live_start /System/gfx/order-live")
            if letter == "f":
                machine.until(b"starting the device failed", 60, turn)
            machine.until(b"its image stays", 60, turn)
            time.sleep(1)
        install(guest, "z")
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        linux_gui.check(machine.count(b"a new place for its image") == 4, f"the place after {why}")
        guest.screenshot("after")
    print(f"PASS starts: another place after {why}", flush=True)


def compute(guest, programs):
    for _ in range(programs):
        guest.enter("yes > /dev/null &")
        time.sleep(.5)


def loaded(machine):
    """Programs compute on all processors. Work that the driver hands over still begins in
    time, or the model refuses to start. This one crashes with the first picture."""
    late, ends = b"starting the device failed with 0xc00000b5", b"exception in driver code"
    with machine.start(fresh=True) as guest:
        install(guest, "l")
        for more, programs in ((2, 2), (6, 8)):
            compute(guest, more)
            for turn in range(10):
                before = machine.count(ends)
                guest.enter("live_start /System/gfx/order-live")
                machine.until(ends, 60, before + 1)
                linux_gui.check(not machine.count(late), f"{programs} programs, start {turn + 1}: late")
                time.sleep(2)
            print(f"PASS loaded: ten starts beside {programs} programs", flush=True)


def spins(machine):
    """A routine for interrupts never ends, and programs compute. The watch ends the driver
    in time, keys work all the while, and the next driver starts."""
    with machine.start(fresh=True) as guest:
        install(guest, "i")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        # More than there are processors
        compute(guest, 8)
        guest.enter("wxe run /system/bin/endless.exe &")
        machine.until(b"NT display: the driver was busy for 1", 60)
        begun = time.monotonic()
        time.sleep(4)
        guest.command("uptime", 90, expected_status=0)
        linux_gui.check(not machine.count(SILENT), "the driver did not hang while the keys were tried")
        machine.until(SILENT, 30)
        took = time.monotonic() - begun
        print(f"   spins: ended after {took:.1f} s", flush=True)
        linux_gui.check(took < 14, "the watch came late")
        # The program sees that its card is gone. Its end must not count for the next command.
        machine.until(b"exited with 78", 30)
        time.sleep(1)
        linux_gui.check(not machine.count(b"a thread stays in the driver"), "a thread stays in the driver")
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60, 2)
        guest.screenshot("after")


def alone(machine):
    """The same on a computer with one processor: the watch ends the driver, and commands
    work again. It passes with a low priority of the watch too, so it says nothing about that."""
    with machine.start(fresh=True, cpus=1) as guest:
        install(guest, "i")
        guest.command("wxe setup", 240, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 120, expected_status=0)
        machine.until(DRAWS, 60)
        guest.enter("wxe run /system/bin/endless.exe &")
        machine.until(SILENT, 40)
        machine.until(b"exited with 78", 30)
        time.sleep(1)
        guest.command("uptime", 90, expected_status=0)


def asked(machine):
    """Somebody asks for a stop while the card is tested after its start, while the driver stops
    it itself after a failed test, and while a routine hangs in the start. Only that one is
    ended by force, by the watch and in its usual time."""
    with machine.start(fresh=True) as guest:
        install(guest, "p")
        silent = 0
        for turn, (letter, what) in enumerate((("p", "tested"), ("q", "failed"), ("n", "hangs"), ("p", "tested again")), 1):
            guest.command(f"cp /System/gfx/{letter}.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
            before = machine.count(STOPPED)
            begun = time.monotonic()
            guest.command("live_start quick /System/gfx/order-live", 90, expected_status=0)
            print(f"   asked {what}: ended after {time.monotonic() - begun:.0f} s", flush=True)
            linux_gui.check(machine.count(LOADED) == turn, f"{what}: the driver did not start")
            linux_gui.check(not machine.count(CUT_OFF), f"{what}: cut off")
            silent += letter == "n"
            linux_gui.check(machine.count(SILENT) == silent, f"{what}: the watch")
            # One that has stopped its card leaves its place to the next start.
            if letter != "n":
                machine.until(b"its image is out of use", 30, turn - silent)
                linux_gui.check(machine.count(b"its image stays") == silent, f"{what}: its image stays")
            linux_gui.check(machine.count(STOPPED) - before == (letter != "n"), f"{what}: not stopped by its driver")
            linux_gui.check(time.monotonic() - begun < 40, f"{what}: too late")
            linux_gui.check(not machine.count(b"a thread stays in the driver"), "a thread stays in the driver")
            print(f"PASS asked: {what}", flush=True)
        linux_gui.check(machine.count(b"it failed the proof") == 1, "another test failed")
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        before = machine.count(DRAWS)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60, before + 1)


def named(machine):
    """The driver names pages that its card uses, gives one mark back twice and keeps another.
    It starts, draws and ends, and the next start has nothing left of that."""
    with machine.start(fresh=True) as guest:
        install(guest, "m")
        for turn in (1, 2):
            guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            linux_gui.check(machine.count(b"a list that the card shall no longer use is not known") == turn, "the second return")
            guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
            machine.until(b"the driver has left 1 lists that its card could use", 20, turn)
            linux_gui.check(machine.count(STOPPED) == turn and not machine.count(CUT_OFF), "no clean stop")


def lit(machine):
    """A card with a monitor whose driver never comes back from the plain stop, as that of
    NVIDIA. The output is switched off before, and it starts again on the same card."""
    with machine.start(fresh=True) as guest:
        install(guest, "6")
        for turn in (1, 2):
            guest.command("live_start /System/gfx/order-first", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            machine.until(b"handed over, moved by", 20, turn)
            guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
            machine.until(STOPPED, 20, turn)
            linux_gui.check(machine.count(b"the monitor sleeps 0x0") == turn, "the monitor was not put to sleep")
            linux_gui.check(not machine.count(CUT_OFF), "the driver was cut off")
    print("PASS lit: stopped with its monitor", flush=True)


def messages(machine):
    """A driver turns the message interrupts of its card off, or a reset of the card does.
    The system keeps them, and sets them again."""
    with machine.start(fresh=True) as guest:
        install(guest, "7")
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        machine.until(b"to the switches of its messages", 5)
        machine.until(b"messages of the card set again", 10)
        time.sleep(3)
        linux_gui.check(machine.count(b"messages of the card set again") == 1, "set again more than once")
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        machine.until(STOPPED, 20)
    print("PASS messages: kept and set again", flush=True)


def firmware(machine):
    """The BIOS of the card is only in a method of the firmware, as in a notebook. The driver
    asks for it at its start and does not start with a wrong answer."""
    table = machine.output / "firmware.aml"
    subprocess.run([os.environ.get("IASL", "iasl"), "-p", table.with_suffix(""),
                    Path(__file__).with_name("firmware_methods.asl")], check=True, stdout=subprocess.DEVNULL)
    machine.cards = [*SECOND, "-acpitable", f"file={table}"]
    with machine.start(fresh=True) as guest:
        install(guest, "b")
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        for line in (b"method _ROM of the firmware: Some(Done), 20 bytes", b"method ZZZZ of the firmware: Some(NoMethod)"):
            linux_gui.check(machine.count(line), f"not in the log: {line!r}")
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        machine.until(STOPPED, 20)


def begins(machine):
    """A deferred call never ends while the driver still starts, and then one of a timer.
    That start may take long, but not such a routine."""
    with machine.start(fresh=True) as guest:
        install(guest, "n")
        for turn, letter in enumerate("nx", 1):
            guest.command(f"cp /System/gfx/{letter}.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
            guest.enter("live_start /System/gfx/order-live")
            machine.until(LOADED, 60, turn)
            begun = time.monotonic()
            machine.until(SILENT, 40, turn)
            print(f"   begins {letter}: ended after {time.monotonic() - begun:.0f} s", flush=True)
            linux_gui.check(not machine.count(DRAWS), "the start was over before the routine hung")
            time.sleep(3)
            linux_gui.check(not machine.count(b"a thread stays in the driver"), "a thread stays in the driver")
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)


def asked_hang(machine):
    """Somebody wants to stop a driver whose start hangs. The watch still ends that start in time, and
    the next driver works."""
    with machine.start(fresh=True) as guest:
        install(guest, "n")
        guest.enter("live_start /System/gfx/order-live &")
        machine.until(LOADED, 60)
        begun = time.monotonic()
        time.sleep(2)
        guest.enter("live_start stop now /System/gfx/order &")
        machine.until(SILENT, 40)
        print(f"   asked_hang: ended after {time.monotonic() - begun:.0f} s", flush=True)
        linux_gui.check(not machine.count(DRAWS), "the start was over before the routine hung")
        linux_gui.check(not machine.count(CUT_OFF), "the stop did not leave it to the watch")
        time.sleep(3)
        linux_gui.check(not machine.count(b"a thread stays in the driver"), "a thread stays in the driver")
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1, "the next driver did not stop its card itself")


def off(machine):
    """The computer restarts, and the driver never comes back from stopping its card. That
    is soon over, the card is reset, and it is no failure: the driver starts again."""
    with machine.start(fresh=True) as guest:
        install(guest, "s")
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.enter("reboot")
        machine.until(b"cards stop before the computer does", 60)
        begun = time.monotonic()
        machine.until(b"NT display: all cards are at rest", 15)
        took = time.monotonic() - begun
        linux_gui.check(machine.count(CUT_OFF) == 1 and not machine.count(SILENT), "it was not cut off at once")
        linux_gui.check(took < 9, f"switching off took {took:.0f} s")
        linux_gui.check(not machine.count(b"a thread stays in the driver"), "a thread stays in the driver")
    with machine.start() as guest:
        guest.command("cat /System/Drivers/nt.failed", 90, expected_status=1)
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.command("live_start stop /System/gfx/order", 60, expected_status=0)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "the driver after a restart")


def paused(machine):
    """The whole computer stands still while the driver is busy for a few seconds. Both
    together are longer than the watch has patience, but the driver could not work
    meanwhile. So it stays and stops its card itself later."""
    with machine.start(fresh=True) as guest:
        install(guest, "d")
        guest.command("wxe setup", 120, expected_status=0)
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.enter("wxe run /system/bin/endless.exe &")
        machine.until(b"NT display: the driver was busy for 2", 60)
        # Its clock goes on, unlike after "stop" in the monitor of QEMU.
        guest.process.send_signal(signal.SIGSTOP)
        time.sleep(15)
        guest.process.send_signal(signal.SIGCONT)
        time.sleep(8)
        linux_gui.check(not machine.count(b"NT display: stopped, "), "the watch ended a driver that could not work")
        guest.enter("live_start stop /System/gfx/order")
        machine.until(b"stopped: true", 60)
        linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(CUT_OFF), "the driver did not stop its card itself")


def held(machine):
    """A thread of a stopped driver never comes back. Its card gets no other driver, and
    the system goes on. Needs a kernel with the feature display-held-test."""
    with machine.start(fresh=True) as guest:
        install(guest, "s")
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
        guest.command("live_start stop /System/gfx/order", 90, expected_status=0)
        machine.until(b"a thread stays in the driver, the card stays out of use", 30)
        guest.command(f"cp /System/gfx/g.conf /System/Drivers/nt/{CARDS[0]}/driver.conf", 90, expected_status=0)
        loaded = machine.count(LOADED)
        for turn in (1, 2):
            out = guest.command("live_start /System/gfx/order-live", 60, expected_status=1)
            linux_gui.check(b"live start: -38" in out and machine.count(LOADED) == loaded, f"start {turn}: {out!r}")
        guest.command("ls /System/bin", 90, expected_status=0)
        guest.screenshot("after")
        guest.command("sync", 90)
    with machine.start(fresh=True) as guest:
        guest.command("live_start /System/gfx/order-live", 90, expected_status=0)
        machine.until(DRAWS, 60)
    print("PASS held: no other driver until the computer starts again", flush=True)


def worn(machine):
    """A driver as large as that of a vendor is cut off six times. Each start after that gets
    its former place and works, the desktop goes on, and no memory is lost for good."""
    folder = "/System/Drivers/nt/1af4-1050"
    refused = b"this driver did not end properly several times, restart the computer"
    with machine.start(fresh=True) as guest:
        install(guest, "s")
        guest.command(f"cp /System/gfx/gpusim_large.sys {folder}/gpusim.sys", 90, expected_status=0)
        for turn in range(1, 7):
            guest.command("live_start /System/gfx/order-large-live", 90, expected_status=0)
            machine.until(DRAWS, 60, turn)
            guest.command("live_start stop /System/gfx/order-large", 90, expected_status=0)
            linux_gui.check(machine.count(CUT_OFF) == turn and not machine.count(refused), f"turn {turn}: not cut off")
            linux_gui.check(machine.count(b"its image is out of use") == turn, f"turn {turn}: its memory stays")
        guest.command("live_start /System/gfx/order-large-live", 90, expected_status=0)
        machine.until(DRAWS, 60, 7)
        linux_gui.check(machine.count(b"a new place for its image") == 1, "another start took new memory")
        linux_gui.check(machine.count(b"the former place for its image") == 6, "not the former place")
        linux_gui.check(machine.count(b"interrupts, 1 blocks with 292 KiB") == 6, "more or less memory each time than one start has")
        places = re.findall(rb"large block at ([0-9a-fA-Fx]+)", machine.log.read_bytes())
        linux_gui.check(len(places) == 7 and len(set(places)) == 1, f"not the same block at each start: {places}")
        seen = []
        for name in ("before", "after"):
            guest.screenshot(f"worn-{name}")
            seen.append(machine.log.with_name(f"{machine.log.stem}-worn-{name}.png").read_bytes())
            guest.command("ls /System/bin", 90, expected_status=0)
        linux_gui.check(seen[0] != seen[1], "the picture stands still")
        guest.command("sync", 90)
    print("PASS worn: cut off six times, each time the driver starts again in its former place", flush=True)


def only_card(machine):
    """The only card, with the numbers of AMD. It shows the picture of the firmware, which does
    not tell whose that is. Its driver is tried without a question. This card has no message
    interrupts, so the driver fails before it starts the card, and the picture stays."""
    order = "/System/gfx/order-amd"
    with machine.start(fresh=True) as guest:
        install(guest, "g", "1002-5046")
        out = guest.command(f"live_start card {order}", 90)
        linux_gui.check(b"attempt: Failed" in out and NO_INTERRUPTS in out and machine.count(LOADED) == 1,
                        f"not tried, or another reason: {out!r}")
        linux_gui.check(machine.count(b"NT display: the card was not started, its picture is still there") == 1,
                        "the picture of the firmware did not come back")
        seen = []
        for name in ("before", "after"):
            guest.screenshot(f"kept-{name}")
            seen.append(machine.log.with_name(f"{machine.log.stem}-kept-{name}.png").read_bytes())
            guest.command("ls /System/bin", 90, expected_status=0)
        linux_gui.check(seen[0] != seen[1], "the picture stands still")
        guest.command("sync", 90)
    print("PASS only: tried at once, and the former display goes on", flush=True)
    machine.quiet_starts(b" failed", f"live_start card {order}")


def install(guest, letter, card=None):
    card = card or CARDS[0]
    folder = f"/System/Drivers/nt/{card}"
    guest.command(f"mkdir -p {folder}", 90, expected_status=0)     # it is there on a later start
    guest.command(f"cp /System/gfx/gpusim.sys {folder}/gpusim.sys", 90, expected_status=0)
    guest.command(f"cp /System/gfx/{letter}.conf {folder}/driver.conf", 90, expected_status=0)


def real(machine):
    """A card with the numbers of AMD beside the desktop: its driver is tried without a
    question, in the running system and on an order for the next start. This card has no
    message interrupts, so the driver fails. The desktop goes on, and there is no other try."""
    card, order = "1002-5046", "/System/gfx/order-amd"
    with machine.start(fresh=True) as guest:
        install(guest, "g", card)
        guest.command(f"cp {order} /System/Drivers/nt.display", 90, expected_status=0)
        guest.command("sync", 90)
    with machine.start() as guest:
        machine.until(LOADED, 60)
        guest.command("cat /System/Drivers/nt.display", 90, expected_status=1)
        guest.screenshot("ordered")
    print("PASS real: loaded with the next start", flush=True)
    with machine.start(fresh=True) as guest:
        install(guest, "g", card)
        out = guest.command(f"live_start card {order}", 90)
        linux_gui.check(b"attempt: Failed" in out and NO_INTERRUPTS in out and machine.count(LOADED) == 1,
                        f"not tried, or another reason: {out!r}")
        guest.command("ls /System/bin", 90, expected_status=0)
        guest.screenshot("after")
        guest.command("sync", 90)
    print("PASS real: loaded at once", flush=True)
    machine.quiet_starts(b" failed", f"live_start card {order}")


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
        guest.command("sync", 90)
    machine.quiet_starts(b" failed")


def many(machine):
    """The watch finds a driver that hangs, 20 times in a row."""
    with machine.start(fresh=True) as guest:
        install(guest, "h")
        for turn in range(1, 21):
            out = guest.command("live_start yes /System/gfx/order", 180)
            linux_gui.check(b"attempt: Failed" in out and machine.count(LOADED) == turn, f"start {turn}: {out!r}")
        guest.command("sync", 90)
        guest.screenshot("after")
    print("PASS many: 20 drivers that hang, each ended and noted", flush=True)


def taken(machine):
    """The card shows the picture of the firmware, which cannot come back. Its driver takes
    the desktop over. Switched off, it stays until the next start. One that crashes starts
    once more, and after a second crash the system goes on without a picture. Needs a
    kernel with display-firmware-picture-test.

    A driver that does not even load leaves the picture of the firmware alone. One that
    draws wrong points is stopped, and hands a plain picture back. One whose start never
    ends is cut off, and the desktop goes back to the picture of before. When the computer
    restarts, the driver stops its card first."""
    kept = b"NT display: the card was not started, its picture is still there"
    again = b"NT display: the driver starts once more, nothing else can show a picture"
    dark = b"NT display: no driver can show a picture"

    def follows(guest, when):
        """The screen still follows the desktop."""
        seen = []
        for name in ("before", "after"):
            guest.screenshot(f"{when}-{name}")
            seen.append(machine.log.with_name(f"{machine.log.stem}-{when}-{name}.png").read_bytes())
            guest.command("ls /System/bin", 90, expected_status=0)
        linux_gui.check(seen[0] != seen[1], "the picture stands still")

    for letter in "gwytj":
        with machine.start(fresh=True) as guest:
            def busy(text, times):
                """The driver crashes after so many pictures, so the desktop has to change."""
                for _ in range(90):
                    if machine.count(text) >= times:
                        return
                    guest.enter("ls /System/bin")
                    time.sleep(.5)
                machine.until(text, 1, times)
            linux_gui.check(machine.count(b"firmware scanout"), "the card does not show the firmware's picture")
            install(guest, letter)
            if letter == "g":
                # Another file than the ordered one
                driver = f"/System/Drivers/nt/{CARDS[0]}/gpusim.sys"
                guest.command(f"cp /System/gfx/order {driver}", 90, expected_status=0)
                guest.command("live_start /System/gfx/order-live", 90, expected_status=1)
                machine.until(kept, 20)
                linux_gui.check(not machine.count(LOADED) and not machine.count(again) and not machine.count(dark),
                                "a file that was not ordered went further")
                follows(guest, "kept")
                guest.command(f"cp /System/gfx/gpusim.sys {driver}", 90, expected_status=0)
                print("PASS taken: a driver that does not load leaves the picture alone", flush=True)
            if letter in "wy":
                guest.command("live_start /System/gfx/order-live", 90, expected_status=1)
                machine.until(b"NT display: the card shows a plain picture again", 20)
                linux_gui.check(not machine.count(ON) and not machine.count(again) and not machine.count(dark),
                                "the driver with wrong points went further")
                reason = b"driver refuses the mode" if letter == "y" else b"NT display: the card is stopped again, "
                linux_gui.check(machine.count(reason) and machine.count(STOPPED) == 1, "no reason, or the card did not stop")
                follows(guest, f"given-back-{letter}")
                print(f"PASS taken: driver {letter}, {'no mode' if letter == 'y' else 'wrong points'}, hands a picture back", flush=True)
                continue
            if letter == "t":
                guest.command("live_start /System/gfx/order-live", 120, expected_status=1)
                machine.until(b"NT display: the driver set no mode, the desktop goes back to the picture of before", 20)
                linux_gui.check(not machine.count(ON) and not machine.count(again) and not machine.count(dark),
                                "the driver that does not start went further")
                follows(guest, "start-hung")
                # Until the next start nothing uses this card.
                guest.command("live_start /System/gfx/order-live", 60, expected_status=1)
                linux_gui.check(machine.count(LOADED) == 1, "a second driver on a card that was not reset")
                print("PASS taken: a start that never ends leaves the picture of before", flush=True)
                continue
            guest.enter("live_start /System/gfx/order-live")
            machine.until(ON, 90)
            if letter == "g":
                time.sleep(20)      # longer than any watch waits
                # Refused until the next start
                guest.command("live_start stop /System/gfx/order", 60, expected_status=1)
                guest.command("ls /System/bin", 90, expected_status=0)
                linux_gui.check(not machine.count(STOPPED) and not machine.count(again) and not machine.count(dark),
                                "the driver did not keep the desktop")
                print("PASS taken: the driver has the desktop and keeps it until the next start", flush=True)
                guest.enter("reboot")
                machine.until(b"NT display: all cards are at rest", 60)
                linux_gui.check(machine.count(STOPPED) == 1 and not machine.count(again), "the card was not stopped once")
                print("PASS taken: the card stops before the computer restarts", flush=True)
                continue
            busy(b"exception in driver code", 1)
            machine.until(again, 30)
            machine.until(ON, 60, 2)
            print("PASS taken: after a crash the same driver shows the desktop again", flush=True)
            busy(b"exception in driver code", 2)
            machine.until(dark, 60)
            linux_gui.check(machine.count(again) == 1 and machine.count(LOADED) == 2, "more starts than one again")
            guest.enter("sync")
            time.sleep(3)
            guest.command("ls /System/bin", 90, expected_status=0)
            out = guest.command("cat /System/Drivers/nt.failed", 90, expected_status=0)
            linux_gui.check(b"00-08-0" in out, f"the mark names another card: {out!r}")
    print("PASS taken: after the second crash the system goes on", flush=True)


def slow(machine):
    """With display-firmware-picture-test: a start that takes 15 seconds, as long as NVIDIA's
    driver needs, gets the desktop and keeps it. Otherwise, with the picture of another
    driver before: a start that never ends gives the desktop back, and the screen works."""
    with machine.start(fresh=True) as guest:
        firmware = bool(machine.count(b"firmware scanout"))
        install(guest, "2" if firmware else "v")
        begun = time.monotonic()
        guest.enter("live_start /System/gfx/order-live")
        machine.until(ON if firmware else b"NT display: the desktop is back on", 60)
        took = time.monotonic() - begun
        print(f"   slow: {'the desktop is there' if firmware else 'back'} after {took:.0f} s", flush=True)
        linux_gui.check(took >= 14 if firmware else took < 40, "not the time that was wanted")
        time.sleep(10)
        linux_gui.check(machine.count(ON) == firmware and not machine.count(b"no driver can show a picture"),
                        "the desktop did not stay where it belongs")
        seen = []
        for name in ("before", "after"):
            guest.screenshot(f"slow-{name}")
            seen.append(machine.log.with_name(f"{machine.log.stem}-slow-{name}.png").read_bytes())
            guest.command("ls /System/bin", 90, expected_status=0)
        # The model draws in its own memory only. QEMU goes on showing the picture of the firmware.
        linux_gui.check(firmware or seen[0] != seen[1], "the picture stands still")


def dark(machine):
    """The only card. The start of its driver waits for ever, or the driver crashes twice
    with the desktop. Nobody can be sure of a picture then, and somebody presses the power
    button. The next starts show the former display at once. Needs a kernel with
    display-firmware-picture-test."""
    with machine.start(fresh=True) as guest:
        install(guest, "j")
        guest.enter("live_start card /System/gfx/order")
        for _ in range(240):
            if machine.count(b"NT display: no driver can show a picture"):
                break
            guest.enter("ls /System/bin")      # it crashes after so many pictures
            time.sleep(.5)
        machine.until(b"NT display: no driver can show a picture", 5)
        guest.send("system_powerdown")
        guest.process.wait(60)
        print("PASS dark: the power button works", flush=True)
    machine.quiet_starts(b" failed", "live_start card /System/gfx/order")
    with machine.start(fresh=True) as guest:
        linux_gui.check(machine.count(b"firmware scanout"), "the card does not show the firmware's picture")
        # The disk is the one of before, where this driver has already failed.
        guest.command(f"rm {RECORDS}/00-08-0", 90, expected_status=0)
        install(guest, "v")
        begun = time.monotonic()
        # It comes back once the start was given up. What it says tells why nothing was loaded.
        out = guest.command("live_start card /System/gfx/order", 120)
        linux_gui.check(machine.count(LOADED) == 1, f"loaded {machine.count(LOADED)} times: {out!r}")
        machine.until(b"NT display: the driver set no mode, the desktop goes back to the picture of before", 5)
        print(f"   dark: given up after {time.monotonic() - begun:.0f} s", flush=True)
        linux_gui.check(not machine.count(ON), "the driver showed a picture")
        time.sleep(3)
        # There may still be a picture, so the first press only opens the menu.
        guest.send("system_powerdown")
        time.sleep(3)
        linux_gui.check(guest.process.poll() is None, "one press was enough although there may be a picture")
        guest.send("system_powerdown")
        guest.process.wait(60)
        linux_gui.check(machine.count(LOADED) == 1, "the driver started again")
        print("PASS dark: the power button works after a start that hangs", flush=True)
    machine.quiet_starts(b" failed", "live_start card /System/gfx/order")


def hybrid(machine):
    """A notebook: the driver of the card with the screen works, and that of the other card
    fails in its self test. The desktop stays where it is, and only the other card is given up.
    live_start does not ask about the picture, the case sight does."""
    with machine.start(fresh=True) as guest:
        install(guest, "g8")
        out = guest.command("live_start card /System/gfx/order", 90)
        linux_gui.check(b"attempt: Active" in out, f"the card with the screen: {out!r}")
        machine.until(ON, 60)
        for turn, letter in enumerate("hcw", 1):
            install(guest, letter + "9", CARDS[1])
            guest.command(f"rm -f {RECORDS}/00-09-0", 90)
            out = guest.command("live_start card /System/gfx/order9", 180)
            linux_gui.check(b"attempt: Failed" in out and machine.count(LOADED) == 1 + turn, f"the other card, {letter}: {out!r}")
            linux_gui.check(b" failed" in b"\n".join(machine.record(guest, "00-09-0")), f"{letter}: the other card has no record")
            linux_gui.check(b" failed" not in b"\n".join(machine.record(guest)), f"{letter}: the card with the screen was given up")
            linux_gui.check(machine.count(ON) == 1 and not machine.count(b"goes back to"), f"{letter}: the desktop has moved")
            guest.command("ls /System/bin", 90, expected_status=0)
            guest.screenshot(f"after-{letter}")
            print(f"PASS hybrid: the other card fails with {letter}, the desktop goes on", flush=True)
        guest.command("sync", 90)
        machine.cut(guest)
    with machine.start() as guest:
        time.sleep(20)
        out = guest.command("live_start card /System/gfx/order9", 60)
        linux_gui.check(b"attempt: Failed" in out and not re.search(rb"NT driver Sim[hcw]: loaded at", machine.log.read_bytes()), f"the other card was tried again: {out!r}")
        guest.screenshot("next")
    print("PASS hybrid: the next start leaves the other card alone", flush=True)


# Case: cards, what happens
CASES = {
    "found": (SECOND, None), "taken": (DESKTOP, None), "slow": (DESKTOP, None),
    "sight": (DESKTOP, None), "marker": (DESKTOP, None), "picture": (DESKTOP, None), "works": (DESKTOP, None),
    "selftest": (SECOND, "k"), "hang": (SECOND, "h"), "reset": (SECOND, "r"),
    "crash": (SECOND, "c"), "wrong": (SECOND, "w"),
    "blind": (SECOND, None), "runs": (SECOND, "g"), "again": (SECOND, None), "worn": (BEHIND, None), "busy": (SECOND, None),
    "held": (SECOND, None), "pointer": (SECOND, None), "guarded": (SECOND, None), "shared": (SECOND, None), "gone": (SECOND, None),
    "order": (SECOND, None), "ranges": (SECOND, None), "events": (SECOND, None), "opened": (SECOND, None), "lent": (SECOND, None), "lent_crash": (SECOND, None), "quick": (SECOND, None), "hung": (SECOND, None), "moved": (SECOND, None),
    # OVMF has no driver for ati-vga. Its picture is in main memory, so anyOS cannot
    # know that it is not the one of the only card.
    "only": (["-vga", "none", "-device", "ramfb", "-device", "ati-vga,addr=8"], None),
    "real": (["-vga", "std", "-device", "ati-vga,addr=8"], None),
    "two": ([*SECOND, "-device", "virtio-gpu-pci,addr=9"], None), "many": (SECOND, None),
    "aside": ([*SECOND, "-device", "virtio-gpu-pci,addr=9"], None),
    "both": ([*SECOND, "-device", "virtio-gpu-pci,addr=9"], None),
    "loaded": (SECOND, None), "spins": (SECOND, None), "alone": (SECOND, None), "starts": (SECOND, None), "paused": (SECOND, None), "begins": (SECOND, None), "asked": (SECOND, None), "asked_hang": (SECOND, None), "off": (SECOND, None), "named": (SECOND, None), "lit": (SECOND, None), "messages": (SECOND, None), "firmware": (SECOND, None),
    "dark": (DESKTOP, None),
    "hybrid": ([*DESKTOP, "-device", "virtio-gpu-pci,addr=9"], None),
}

OTHERS = {"blind": blind, "only": only_card, "real": real, "two": two, "many": many, "again": again, "worn": worn, "found": found, "busy": busy, "held": held,
          "pointer": pointer, "guarded": guarded, "shared": shared, "gone": gone, "order": order, "ranges": ranges, "events": events, "opened": opened, "lent": lent, "lent_crash": lent_crash, "hung": hung, "quick": quick, "aside": aside, "both": both, "loaded": loaded, "spins": spins, "alone": alone, "starts": starts,
          "paused": paused, "begins": begins, "asked": asked, "asked_hang": asked_hang, "off": off, "named": named, "firmware": firmware, "lit": lit, "messages": messages, "taken": taken, "moved": moved, "dark": dark, "slow": slow, "hybrid": hybrid}


def run(args, work):
    anyelf = args.base.resolve(strict=True) / "buildsystem/anyelf"
    built = {name: None for name in PROGRAMS} if args.installed else programs(work, anyelf, PROGRAMS)
    tool = start_program(work, anyelf)
    subprocess.run(["bash", REPO / "tests/drivers/nt/build.sh", work / "own"], check=True)
    apart = work / "apart"  # endless.exe has the same source and name
    apart.mkdir()
    hangs = work / "hangs"
    hangs.mkdir()
    flat = work / "kernel.bin"
    subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
    model = work / "own/gpusim.sys"
    order = work / "order"
    numbers = [card.replace("-", ":") for card in CARDS]
    order.write_text(f"00:08.0 {VIOGPU.replace('1af4:1050', numbers[0])} {hashlib.sha256(model.read_bytes()).hexdigest()}\n")
    amd = work / "order-amd"
    amd.write_text(order.read_text().replace(VIOGPU.replace('1af4:1050', numbers[0]), AMD))
    # The kernel tells an order for the running system from one for the next start.
    amd_live = work / "order-amd-live"
    amd_live.write_text(amd.read_text().rstrip() + " live\n")
    live = work / "order-live"
    live.write_text(order.read_text().rstrip() + " live\n")
    first = work / "order-first"
    first.write_text(order.read_text().rstrip() + " live first\n")
    second = work / "order-second"
    second.write_text(order.read_text().rstrip() + " live second\n")
    large = work / "own/gpusim_large.sys"
    order_large = work / "order-large"
    order_large.write_text(f"01:00.0 {VIOGPU} {hashlib.sha256(large.read_bytes()).hexdigest()}\n")
    large_live = work / "order-large-live"
    large_live.write_text(order_large.read_text().rstrip() + " live\n")
    other = work / "order9"
    other.write_text(order.read_text().replace(f"00:08.0 {numbers[0]}", f"00:09.0 {numbers[1]}"))
    other_live = work / "order9-live"
    other_live.write_text(other.read_text().rstrip() + " live\n")
    (work / "quick").mkdir()
    files = [(flat, "/System/kernel.bin"), (built["init"], "/System/init"), (built["driverctl"], "/System/bin/driverctl"),
             (built["svc"], "/System/bin/svc"), (built["notifyd"], "/System/notifyd"),
             (built["wxe"], "/System/bin/wxe"), (tool, "/System/bin/live_start"),
             (windows_display_work.build(work, 64, "-DENDLESS"), "/System/bin/endless.exe"),
             *((windows_display_work.build(apart, bits), f"/System/bin/work{bits}.exe") for bits in (64, 32)),
             (windows_display_work.build(work / "quick", 64, "-DQUICK"), "/System/bin/quick.exe"),
             (windows_display_work.build(hangs, 64, "-DHANGS"), "/System/bin/hangs.exe"),
             (windows_display_visit.build(work, "leave", "-DLEAVE"), "/System/bin/leave.exe"),
             (windows_display_visit.build(work, "visit"), "/System/bin/visit.exe"),
             *((windows_display_work.pointer(work, bits), f"/System/bin/pointer{bits}.exe") for bits in (64, 32)),
             *((windows_display_work.order(work, bits, name), f"/System/bin/{name}{bits}.exe")
               for name in ("order", "ranges", "events", "opened") for bits in (64, 32)),
             (built["compositor"], args.compositor),
             (built["settings"], "/Applications/Settings.app/Settings"),
             *((p, f"/System/translations/{p.name}") for p in sorted((REPO / "sysroot/System/translations").glob("*.json"))),
             (built["devicemanager"], "/Applications/Device Manager.app/Device Manager"),
             (order, "/System/gfx/order"), (live, "/System/gfx/order-live"), (first, "/System/gfx/order-first"), (second, "/System/gfx/order-second"), (other, "/System/gfx/order9"), (other_live, "/System/gfx/order9-live"),
             (amd, "/System/gfx/order-amd"), (amd_live, "/System/gfx/order-amd-live"), (model, "/System/gfx/gpusim.sys"),
             (large, "/System/gfx/gpusim_large.sys"), (order_large, "/System/gfx/order-large"), (large_live, "/System/gfx/order-large-live")]
    # The self test is cut while the card hangs, so that it surely runs.
    for letter, name in {"k": "Simh", "h": "Simh", "r": "Simr", "c": "Simc", "w": "Simw", "s": "Sims", "l": "Siml", "i": "Simi", "n": "Simn", "x": "Simx", "d": "Simd", "g": "Simg", "p": "Simp", "q": "Simq", "z": "Simz", "f": "Simf", "o": "Simo", "u": "Simu", "a": "Sima", "e": "Sime", "m": "Simm", "b": "Simb", "j": "Simj", "t": "Simt", "v": "Simv", "y": "Simy", "6": "Sim6", "7": "Sim7", "2": "Sim2", "9": "Sim9"}.items():
        about = work / f"{letter}.conf"
        about.write_text(f"service={name}\nimage=gpusim.sys\nclass=display\nmatch=1AF4:1050\nmatch=1002:5046\n"
                         + "".join(f"match={n.upper()}\n" for n in sorted(set(numbers)) if n != "1af4:1050"))
        files.append((about, f"/System/gfx/{letter}.conf"))
        # For one card only, so that two cards get different drivers
        for place, number in zip("89", numbers):
            single = work / f"{letter}{place}.conf"
            single.write_text(f"service={name}\nimage=gpusim.sys\nclass=display\nmatch={number.upper()}\n")
            files.append((single, f"/System/gfx/{letter}{place}.conf"))
    package = sorted(p for p in args.package.iterdir() if p.suffix != ".pdb")
    files += [(p, f"/System/gfx/good/{p.name}") for p in package]
    inf = next(p.name for p in package if p.suffix == ".inf")
    if args.anyui:
        files.append((args.anyui, "/Libraries/libanyui.so"))
    if args.installed:
        # Everything that is a part of the system stays as the image has it.
        files = [(source, target) for source, target in files
                 if source is not None and target.startswith(("/System/gfx/", "/System/bin/")) and target != "/System/bin/wxe"]
        print("   only these programs are new:", *sorted(t for _, t in files if t.startswith("/System/bin/")), flush=True)
    for case in args.cases:
        cards, letter = CASES[case]
        machine = Machine(args, work, files, case, cards)
        machine.cuts = bool(letter) or case not in OTHERS or "cut" in OTHERS[case].__code__.co_names
        try:
            if case == "sight":
                sight(machine, inf)
            elif letter:
                beside(machine, letter)
            elif case in OTHERS:
                OTHERS[case](machine)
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
    cli.add_argument("--installed", action="store_true", help="test the system of the image as it is, for example that of a release")
    cli.add_argument("--compositor", default="/System/compositor/compositor", help="its place in the image")
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("cases", nargs="*", default=[c for c in CASES if c not in ("held", "pointer", "guarded", "shared", "gone", "taken", "dark", "hybrid")], metavar="CASE", help=", ".join(CASES))
    cli.add_argument("--cards", metavar="A:B,C:D", help="numbers of the cards in place 8 and 9, as the kernel gives them")
    args = cli.parse_args()
    if args.cards:
        CARDS[:] = args.cards.lower().replace(":", "-").split(",")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as tmp:
        run(args, Path(tmp))
